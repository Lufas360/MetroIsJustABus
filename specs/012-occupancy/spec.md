# Feature Specification: Occupancy

**Feature Branch**: `012-occupancy`

**Created**: 2026-12-04

**Status**: Draft, spec review decisions 2026-12-05 (awaiting `review-spec` approval)

**Owner**: Simão Cavaleiro

**Requirements**: FR-11, FR-29, FR-30, FR-31, FR-47 (team plan, feature 012); decisions D-06, D-14
and D-16. Constrained by FR-05, FR-12, FR-15, FR-41, FR-43, FR-45, FR-46, NFR-03, NFR-09, NFR-10,
NFR-11 and NFR-13. FR-31 is a stretch goal in the team plan ("Stretch FR-31 report if time
permits"). The passenger occupancy label on screen belongs to 009d, the staff occupancy dashboard to
010 (FR-39), and validation itself to 007.

**Input**: User description: "Feature 012 occupancy, as in docs/team-plan.md (FR-11, FR-29, FR-30,
FR-31, FR-47). Not on develop yet: 003's plan and contracts are in open PR #52, with the door-count
fixtures in its plan.md; the rest of 003's stack (#54–#57, #105) is also open."

## Clarifications

### Session 2026-12-05 (spec review)

- Q: Does occupancy start at zero for each bus on each dated trip, without carrying people over from
  one trip to the next (ASM-02)? → A: Yes, accepted. Answered by Simão (owner).
- Q: Who may change a bus's capacity (ASM-03)? → A: Administrators only, accepted. Answered by Simão
  (owner).
- Q: Which capacity does a trip use (OCC-012)? → A: The capacity of the bus in effect at the
  `recorded_at` of that bus's first count on the trip, so the result does not depend on delivery
  order. Replaces "in effect when that bus's first count on the trip is processed". Answered by Simão
  (owner).
- Analysis, same day: OCC-019 follows the H4 gate (one approving review; Miguel asked to check the
  rows); ASM-09 names the attribution windows of research R12; an administrator may change the
  capacity of a disabled bus (OCC-013). Answered by Simão (owner).
- Second analysis, same day: in the staff active view, the number of flagged counts is that of the
  trip's current vehicle, as the contract says (OCC-010); the history shows them per bus. Answered
  by Simão (owner).
- Planning, same day: the live subscription carries the level without the time of the latest count,
  which would otherwise send an update for every count against OCC-015 (OCC-009); the staff
  trip-history route is also new and joins OCC-019's list.

## Inputs this feature consumes

| Input | Source | Status |
| --- | --- | --- |
| Telemetry v1 `passenger_count` message (vehicle, dated trip, stop, boarded, alighted, `recorded_at`, sequence), shared per-vehicle sequence, deterministic event id | `crates/contracts/src/telemetry.rs` on `develop` | Merged; shape unchanged by this feature |
| Consumer responsibilities: identity-based deduplication in the same transaction as history, acknowledge after commit, conflicting copy is an anomaly, counts only from sensors, "occupancy must handle late counts according to 012's reviewed rule; simply ignoring every lower sequence is insufficient" | 003 [telemetry delivery](https://github.com/Lufas360/MetroIsJustABus/blob/003-telemetry-plan/specs/003-telemetry-ingest/contracts/telemetry-delivery.md), section "Consumer responsibilities" | Open PR #52 (with #54–#57, #105) |
| Retention: operational telemetry (stop, count, status) kept without age expiry | 003 telemetry delivery, section "Retention decision" (PR #57) | Open |
| Door-count fixtures of the simulator: never above 136, final stop alights everyone, trips pass through low, medium and full; anomaly fixtures belong in 012's integration tests | 003 `plan.md` (PR #52) | Open |
| `telemetry.v1.passenger_count.>` is not consumed by 004 and is left to 012 | [004 telemetry consumer](../004-live-tracking-delays/contracts/telemetry-consumer.md) | Merged |
| Dated trip matching, service date in the dated trip id, active trips, a trip's current vehicle and when a trip stops being active (LIV-009, LIV-019) | [004 spec](../004-live-tracking-delays/spec.md) | Merged (004 Built) |
| Live subscription `GET /api/v1/live` and its events | [004 HTTP contract](../004-live-tracking-delays/contracts/http-api.md); 004 ASM-05 says 012 may add occupancy to it | Merged |
| Access rows `GET /api/v1/trips/{id}/occupancy` P (coarse label only) and `GET /api/v1/admin/occupancy` Op (exact view) | [002 access matrix](../002-auth-roles-devices/contracts/access-matrix.md) | Merged (scaffolds answer `501` naming FR-29) |
| Bus registry: devices of type bus, registered by administrators (FR-40); `device_id` equals `vehicle_id` | 002 | Merged |
| Validations with ticket, validator, bus, time and kind (`first`, `transfer`, `rescan`, `rejected`); only `first` and `transfer` are journeys | 007 spec (QRV-005, QRV-008), PR #77 stack | Open; needed only by FR-31 and by the FR-30 end-to-end check |
| Audit log written in the same transaction as a staff change | FR-41, 013 | Audit table on `develop` |

If an open PR changes before approval, this spec follows the merged version and records the
difference.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Occupancy is derived from door counts only (Priority: P1)

Each bus reports, at each stop, how many people boarded and how many alighted, as counted by its
door sensors. The system keeps, for each dated trip and the bus running it, the number of people on
board, derived only from those counts, and keeps every count permanently.

**Why this priority**: FR-11 is the base of every other story: without a trustworthy count there is
nothing to show staff or passengers, and D-14 requires that the count comes from sensors alone.

**Independent Test**: For a seeded dated trip, publish a sequence of door counts, including
duplicates, concurrent copies and counts delivered out of order, then read the trip's occupancy and
its stop-by-stop history.

**Acceptance Scenarios**:

1. **Given** an active dated trip with no count yet, **When** its occupancy is read, **Then** it is
   unknown, not zero.
2. **Given** counts at three stops of a trip (boarded 10 alighted 0, boarded 5 alighted 3, boarded 0
   alighted 4), **When** all are processed, **Then** the trip's occupancy is 8 and the history shows
   each stop's boarded, alighted and the count after that stop (10, 12, 8).
3. **Given** the same count is delivered twice, or two copies are processed concurrently, **When**
   both finish, **Then** exactly one count is stored and the occupancy is unchanged by the copy.
4. **Given** the counts of a trip are delivered in a different order from the one in which they were
   recorded, **When** all are processed, **Then** the occupancy and the stop-by-stop history are the
   same as for delivery in recorded order.
5. **Given** a count whose sequence is lower than the vehicle's latest processed position, **When** it
   is processed, **Then** it still enters history and the occupancy (the position watermark does not
   apply to counts).
6. **Given** a received count whose identity was already processed with different content, **When**
   it is processed, **Then** it is recorded as an anomaly and has no second effect.
7. **Given** a count that names a trip outside the active timetable, or a stop that is not on that
   trip, **When** it is processed, **Then** it is stored as unmatched, with the reason, and changes no
   occupancy.
8. **Given** the core service restarts while counts are waiting, **When** it recovers, **Then** each
   count is processed exactly once and none is lost.

---

### User Story 2 - Staff see the exact count, the capacity and sensor anomalies (Priority: P1)

An operator or administrator sees, for each active dated trip, the bus running it, the exact number
of people on board, the bus capacity, the passenger level, and whether the sensors reported
something impossible. Staff can also read the stop-by-stop history of any trip, active or ended.

**Why this priority**: FR-29 gives staff the exact view, FR-47 the anomaly flag, and the occupancy
dashboard of 010 (FR-39) is built on it. Staff are also the only ones who can tell a full bus from a
faulty sensor.

**Independent Test**: Publish counts that drive one trip within range and another below zero and
above capacity, then read the staff view and each trip's history as an operator, and check that a
passenger, an anonymous caller and a device are refused.

**Acceptance Scenarios**:

1. **Given** a trip whose bus has capacity 136 and whose count is 120, **When** an operator reads
   the staff occupancy, **Then** the trip shows the bus, count 120, capacity 136 (54 seated), level
   full and no anomaly.
2. **Given** counts that take a trip's count to -2 (more alighted than on board), **When** staff
   read it, **Then** they see the raw value -2, the count that caused it flagged as a sensor anomaly,
   and the trip flagged.
3. **Given** counts that take a trip's count to 140 on a bus of capacity 136, **When** staff read
   it, **Then** they see 140, the flag, and level full.
4. **Given** a trip whose count went out of range and later came back in range, **When** staff read
   it, **Then** the trip is no longer flagged as currently anomalous, but the count that went out of
   range stays flagged in history and the trip shows how many flagged counts its current vehicle had
   on it (the history shows them per bus).
5. **Given** a trip that has ended, **When** staff read its history, **Then** every stored count is
   still there with its flag, and it is not listed among the active trips.
6. **Given** a passenger session, an anonymous caller or a device key, **When** it calls the staff
   occupancy view, **Then** it is refused as the access matrix defines.

---

### User Story 3 - Passengers see a coarse level (Priority: P1)

A passenger looking at a trip sees whether it is low, medium or full, never the exact count. The
level comes from the count clamped to 0..capacity.

**Why this priority**: FR-29 and D-06 give passengers this advisory view, and 009d's occupancy label
depends on it.

**Independent Test**: Drive a trip's count across each threshold, on a bus of capacity 136 and on a
bus of capacity 100, and read the passenger level after each step.

**Acceptance Scenarios**:

1. **Given** capacity 136, **When** the count is 0, 54, 55, 108, 109 and 136, **Then** the passenger
   level is low, low, medium, medium, full, full.
2. **Given** capacity 100, **When** the count is 39, 40, 80 and 81, **Then** the level is low,
   medium, medium, full (exactly 40% and exactly 80% are medium).
3. **Given** a raw count of -3, **When** a passenger reads the trip, **Then** the level is low; given
   a raw count of 140 on capacity 136, the level is full; neither shows the anomaly.
4. **Given** an active trip with no count yet, **When** a passenger reads it, **Then** the level is
   unknown.
5. **Given** a trip that is not active, **When** a passenger reads its occupancy, **Then** no current
   level is shown for it.
6. **Given** any passenger-facing occupancy answer, **When** it is inspected, **Then** it contains
   no exact count, no capacity and no anomaly flag.

---

### User Story 4 - Passengers receive level changes live (Priority: P2)

A passenger who has the live view open sees a trip's level change without refreshing.

**Why this priority**: FR-15 requires occupancy to be pushed in real time; it builds on Story 3 and
reuses 004's live subscription.

**Independent Test**: Open a live subscription, publish counts that move a trip from low to medium
and then counts that stay medium, and check which updates the subscriber receives.

**Acceptance Scenarios**:

1. **Given** a passenger opens a live subscription, **When** it starts, **Then** the first state
   includes each active trip's level (or unknown).
2. **Given** an open subscription, **When** a count moves a trip from low to medium, **Then** the
   subscriber receives the new level without polling.
3. **Given** an open subscription, **When** a count changes the exact count but not the level,
   **Then** no update about that trip's occupancy is sent.
4. **Given** a subscriber reconnects, **When** the new subscription starts, **Then** it receives the
   current levels again.

---

### User Story 5 - Administrators configure bus capacity (Priority: P2)

An administrator sets the passenger capacity of a registered bus, and the seated places as
information. Buses without a setting use 136, of which 54 seated.

**Why this priority**: FR-47 requires capacity to be configurable per bus; the default already
covers the simulated fleet, so this can follow Stories 1 to 3.

**Independent Test**: Set a bus's capacity to 100, start a trip on it, and check the thresholds and
anomaly limit use 100; check that a trip already running keeps its capacity, that invalid values are
refused, and that each change is audited.

**Acceptance Scenarios**:

1. **Given** a registered bus with no setting, **When** an administrator reads it, **Then** its capacity is 136,
   of which 54 seated.
2. **Given** an administrator sets a bus's capacity to 100 with 40 seated, **When** that bus's first
   count on a trip is recorded after the change, **Then** the trip's level and anomaly limit use
   capacity 100.
3. **Given** a trip whose bus's first count on it was recorded before a capacity change, **When** the
   change is saved, or a count of that trip arrives after it, **Then** that trip keeps the capacity in
   effect at its first count, and staff see which capacity it used.
4. **Given** a capacity of 0 or below, seated places above the capacity or below 0, an unknown bus, or
   a validator device, **When** an administrator submits it, **Then** it is refused and nothing
   changes.
5. **Given** an operator, a passenger or an anonymous caller, **When** it tries to change a capacity,
   **Then** it is refused as the access matrix defines.
6. **Given** a capacity change is saved, **When** the audit log is read, **Then** it has one entry
   with who, when, the bus, and the values before and after, written in the same transaction; a
   refused or failed change leaves no entry.

---

### User Story 6 - Ticketing and occupancy stay independent (Priority: P2)

A validation never changes occupancy, and a full or over-capacity bus never causes a validation to be
refused.

**Why this priority**: FR-30 and D-14 are a team decision and a constitution rule (IV); they must be
shown by tests, not assumed.

**Independent Test**: With 007 available, drive a bus's trip to full and above capacity, validate
tickets on that bus, and compare occupancy before and after.

**Acceptance Scenarios**:

1. **Given** a trip whose level is full, or whose raw count is above capacity, **When** a valid
   ticket is validated on that bus, **Then** the validation is accepted.
2. **Given** a trip's occupancy, **When** any number of validations are recorded on its bus, **Then**
   the occupancy and its history are unchanged.
3. **Given** the occupancy processing is stopped or failing, **When** a ticket is validated, **Then**
   validation works as usual.

---

### User Story 7 - Staff compare validations with boardings (Priority: P3, stretch)

Staff read, per dated trip, the number of people the door sensors counted boarding and the number of
journeys validated on that trip's bus, as a fare-evasion indicator. Reading the report changes
nothing.

**Why this priority**: FR-31 is a stretch goal in the team plan and depends on 007 being merged.

**Independent Test**: Seed a trip with known door counts and validations of each kind on its bus,
some before the trip started and some while the bus ran no trip, read the report, and compare counts
and validations before and after.

**Acceptance Scenarios**:

1. **Given** a trip whose sensors counted 30 boardings and whose bus recorded 22 `first` or
   `transfer` validations while running it, plus 3 rescans and 2 rejections, **When** staff read the
   report, **Then** it shows 30 boardings, 22 validated journeys and a difference of 8; rescans and
   rejections are not journeys.
2. **Given** validations on a bus while it ran no trip, **When** staff read the report, **Then** they
   are shown as not attributed to a trip, not added to any trip.
3. **Given** the report has been read any number of times, **When** counts and validations are
   compared with before, **Then** neither has changed.
4. **Given** a passenger, an anonymous caller or a device, **When** it requests the report, **Then**
   it is refused.

---

### Edge Cases

- **Count before the first stop or with no trip**: a count always names a dated trip and a stop; one
  with an empty or unknown trip is stored as unmatched (OCC-006).
- **Out-of-order counts**: the occupancy after all counts is their sum, whatever the delivery order;
  the stop-by-stop history and the anomaly flags follow the recorded order (`recorded_at`, then
  sequence), so a late count can change the flags of later counts on the same trip (OCC-004).
- **Late count for an ended trip**: it enters that trip's history once and updates its stored
  values; it does not make the trip active again (activity follows 004 LIV-019, which counts do not
  drive) and sends no live update.
- **Replacement bus**: bus A breaks down on a dated trip and bus B takes over. Each bus's sensors
  count only its own doors, so occupancy is kept per bus on the trip, each starting from zero. The
  trip shows the occupancy of its current vehicle (004 LIV-019); staff history shows both.
- **Current vehicle without counts**: if the trip's current vehicle has no count on that trip yet,
  the trip's occupancy is unknown, even if another bus had counts on it.
- **Through-running**: people who stay on the bus from one trip into the next are not carried over;
  each trip starts from zero (ASM-02).
- **Stop visited twice**: counts are summed and ordered by recorded time, so a repeated stop needs no
  special matching.
- **Trip after midnight**: matched to the trip of its own service date, as in 004 (LIV-009).
- **Single count above capacity**: boarded alone larger than the capacity makes the count after that
  stop out of range, so it is flagged like any other out-of-range count.
- **Capacity change mid-trip**: the trip keeps the capacity in effect at the `recorded_at` of its
  bus's first count (OCC-012).
- **Late first count**: a count delivered late but recorded before the bus's earliest known count
  on the trip becomes its first count, so the trip's capacity is the one in effect at that earlier
  time, and the levels and flags follow it (OCC-004, OCC-012).
- **Bus deregistered or disabled after a trip**: its trips keep the capacity they used; history is
  unchanged. An administrator may still change the capacity of a disabled bus (owner decision
  2026-12-05); the change applies as to any bus (OCC-012), and history is unchanged.
- **Counts produced before 012 runs**: they stay in the retained operational stream and are
  processed once when 012's consumer starts (ASM-05).
- **Core database unavailable**: counts are not acknowledged until stored, so they are redelivered;
  occupancy routes answer with an error and never invent a level.
- **Position unknown**: a bus that stops reporting keeps its trip's last level until the trip stops
  being active; on the passenger route the level carries the time of its latest count (the live
  subscription carries the level only, OCC-009).
- **Many subscribers**: occupancy updates use 004's live subscription and its limits; a slow
  subscriber must not delay count processing.

## Requirements *(mandatory)*

### Functional Requirements

- **OCC-001** (FR-11, D-14): The system MUST derive occupancy only from the boarded and alighted
  values of `passenger_count` telemetry. No validation, ticket, schedule or position MUST change it.
- **OCC-002** (FR-11, FR-29): Occupancy MUST be kept per dated trip and per bus running it, starting
  at zero, as the sum of boarded minus the sum of alighted over that bus's counts on that trip. The
  raw value is kept unclamped, so it can be negative or above capacity.
- **OCC-003** (FR-29): A dated trip's current occupancy MUST be that of its current vehicle as 004
  defines it (LIV-019). A trip whose current vehicle has no count on it has unknown occupancy, never
  zero.
- **OCC-004** (FR-12, NFR-03): Counts MUST be ordered by `recorded_at`, ties broken by sequence. The
  count after each stop and its anomaly flag MUST follow that order, and a count delivered late MUST
  take its recorded place, so the result does not depend on delivery order. The position watermark
  MUST NOT apply to counts.
- **OCC-005** (FR-12, NFR-03): Counts MUST be deduplicated by event identity, recorded in the same
  transaction as their effect and acknowledged only after that transaction commits. Concurrent copies
  MUST produce one effect. A received count whose identity was already processed with different
  content MUST be recorded as an anomaly and MUST NOT produce a second effect.
- **OCC-006** (FR-11): A count that cannot be matched to a dated trip of the active timetable and a
  stop on that trip MUST be stored as unmatched, with the reason, and MUST NOT change any occupancy.
  Matching MUST use the service date in the dated trip id (as 004 LIV-009).
- **OCC-007** (FR-45): Every count, matched or unmatched, and the values derived from it MUST be kept
  permanently.
- **OCC-008** (FR-29, D-16): The passenger level MUST be computed from the count clamped to
  0..capacity: low when it is below 40% of capacity, medium from 40% to 80% inclusive, full above 80%.
  The comparison MUST be exact, with no rounding (for capacity 136: low 0–54, medium 55–108, full
  109–136).
- **OCC-009** (FR-29, FR-43): Passengers and anonymous callers MUST see, per dated trip, only the
  level (low, medium, full or unknown) and the time of the latest count it comes from. No public
  answer or live event MUST contain the exact count, the capacity or an anomaly flag. A trip that is
  not active MUST show no current level. The live subscription carries the level only, without the
  time, so that a count that does not change the level sends nothing (OCC-015).
- **OCC-010** (FR-29, FR-46, FR-43): Staff (operator or admin) MUST see, for each active dated trip,
  the bus, the exact raw count, the capacity used (with seated places), the level, whether the
  current count is out of range, the number of flagged counts of the trip's current vehicle on the
  trip, and the time of the latest count (all of the current vehicle, as OCC-003); and, for any trip that ever had counts, active or ended, its stop-by-stop history (stop,
  boarded, alighted, count after, flag, bus). Passengers, anonymous callers and devices MUST be
  refused as the access matrix defines.
- **OCC-011** (FR-47, D-16): Any count after which the raw occupancy is below 0 or above the capacity
  used MUST be flagged to staff as a sensor anomaly. A trip MUST be shown as currently anomalous while
  its current raw count is out of range.
- **OCC-012** (FR-47): The system MUST store a passenger capacity per registered bus, with seated
  places as information; a bus without a setting has capacity 136, of which 54 seated. A trip MUST
  use the capacity of its bus in effect at the `recorded_at` of that bus's first count on the trip
  (the earliest by recorded order), so the result does not depend on delivery order; a capacity
  change applies to trips whose first count is recorded after it. Owner decision 2026-12-05.
- **OCC-013** (FR-47, FR-40, FR-43): Only administrators MUST be able to change a bus's capacity. The
  capacity MUST be a whole number of at least 1 and the seated places a whole number from 0 to the
  capacity; any other value, an unknown bus or a device that is not a bus MUST be refused with no
  change. A disabled bus is not refused (owner decision 2026-12-05).
- **OCC-014** (FR-41): Each capacity change MUST write one audit entry (who, when, which bus, values
  before and after) in the same transaction as the change; a refused or failed change MUST leave no
  entry.
- **OCC-015** (FR-15): The live subscription MUST include each active trip's level (or unknown) in
  its first state, and MUST push a trip's level when it becomes known or changes. A count that does
  not change the level MUST NOT send an occupancy update. The change MUST be backward compatible for
  existing subscribers.
- **OCC-016** (FR-30, D-14): A validation MUST NOT change occupancy or its history, and occupancy,
  capacity or an occupancy outage MUST NOT cause a validation to be refused or delayed. 012 MUST NOT
  add any input from occupancy to validation.
- **OCC-017** (NFR-10, NFR-13): Stopping or failing occupancy processing MUST NOT make browsing, live
  positions and delays, or validation unavailable. After a restart, counts not yet acknowledged MUST
  be processed exactly once, and none MUST be lost.
- **OCC-018** (FR-31, stretch): Staff MUST be able to read, per dated trip, the door-sensor boardings
  (the sum of boarded over every bus on the trip) and the validated journeys (`first` and `transfer`
  validations, as 007 defines journeys) recorded on a bus while it was running that trip. Validations
  on a bus that was running no trip MUST be shown as unattributed. The report MUST be read-only and
  MUST change neither counts nor validations. Only staff MUST be able to read it.
- **OCC-019** (FR-43): The capacity routes, the staff trip-history route and the FR-31 report route
  are not in the 002 access matrix; each MUST get its own access-matrix row, approved with the Plan
  gate's one approving review (team plan H4, owner decision 2026-12-05). The 002 contract owner
  (Miguel) is asked to check the rows; his own approval is not required. Capacity is stored in its
  own table that references the 002 bus registry (`devices`); the registry itself is not changed.

### Key Entities

- **Door count record**: event identity, vehicle, dated trip, stop, boarded, alighted, `recorded_at`,
  sequence, matched or unmatched with its reason, the count after this stop, and its anomaly flag.
  Permanent.
- **Trip occupancy**: dated trip and bus, current raw count, capacity used and seated places, number
  of flagged counts, time of the latest count. One per bus that reported counts on the trip.
- **Bus capacity**: registered bus, capacity, seated places, when and by whom it was last changed.
  Default 136 and 54 when not set.
- **Passenger level**: low, medium, full or unknown; derived, never stored as the only value.
- **Telemetry anomaly** (shared with 004): a conflicting copy of an already processed count (same
  identity, other content, any telemetry kind), an undecodable message, or an identity mismatch.
- **Fare-evasion indicator** (stretch): per dated trip, door-sensor boardings, validated journeys,
  the difference; plus unattributed validations per bus. Computed on read, never stored over counts or
  validations.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Level tests at capacity 136 (counts -1, 0, 54, 55, 108, 109, 136, 137) and at capacity
  100 (39, 40, 80, 81) give 0 incorrect levels and flag exactly the out-of-range counts.
- **SC-002**: For a trip of 5 counts, every one of the 120 delivery orders gives the same occupancy,
  the same stop-by-stop history and the same flags; duplicate, concurrent-duplicate and
  conflicting-copy tests give exactly one stored effect per event identity, including across a core
  restart.
- **SC-003**: 100% of passenger-facing occupancy answers and live events checked by the tests contain
  no exact count, capacity or anomaly flag, and every staff occupancy route refuses passengers,
  anonymous callers and devices.
- **SC-004**: With occupancy processing stopped, browsing, live positions, delays and validation keep
  answering; after it restarts, a backlog of counts produced meanwhile is processed with 0 lost and 0
  counted twice.
- **SC-005**: With 007 available, a valid ticket on a bus whose trip is full or above capacity is
  accepted in 100% of attempts, and occupancy is identical before and after any number of
  validations. Until 007 is merged this check is reported as pending, not as passed.
- **SC-006**: Every saved capacity change has exactly one audit entry, every refused change has none,
  and a trip already running keeps its capacity after a change.
- **SC-007**: In the end-to-end run, a passenger with the live view open sees a trip's new level
  within 10 seconds of the count that changed it being recorded by the bus. This is recorded as
  evidence for the buses available in that run; the load figure belongs to 015 (NFR-12).
- **SC-008** (stretch): For seeded trips, the report's boardings, validated journeys and unattributed
  validations match the seeded values exactly, and counts and validations are unchanged after it is
  read.

## Assumptions

- ASM-01: The `passenger_count` message keeps its v1 shape and subject; it reports per stop the
  people boarded and alighted (deltas), not a running total.
- ASM-02: Occupancy starts at zero for each bus on each dated trip and is not carried from one trip
  to the next. This matches FR-29 ("each trip") and 003's fixtures (the final stop alights
  everyone). Owner decision, accepted by Simão at spec review on 2026-12-05.
- ASM-03: Capacity is changed by administrators, because registering buses is an administrator task
  (FR-40, 002 access matrix). Owner decision, accepted by Simão at spec review on 2026-12-05.
- ASM-04: The 003 consumer responsibilities and retention rule (PR #52 with #57) are the contract.
  They are open PRs; approval is not claimed beyond what the PRs record.
- ASM-05: Counts produced before 012's consumer exists are available to it only because operational
  telemetry is retained (PR #57). If that retention does not merge, counts older than the stream's
  retention are lost and this is recorded, not hidden.
- ASM-06: The staff view is read on request; 010's dashboard can refresh it. A staff live stream is
  out of scope.
- ASM-07: The passenger level is advisory (D-06): no route, booking or validation is limited by it.
- ASM-08: The thresholds (40%, 80%) and the capacity 136 / 54 seated are illustrative values from
  D-16 (manufacturer figure, not a verified legal limit).
- ASM-09: For FR-31, a validation belongs to the dated trip its bus was running when the validation
  was recorded. That is taken from the bus's window on the trip, from the first to the last
  `recorded_at` of its matched stop events and counts (research R12), because 004 keeps only each
  vehicle's current trip; 007 records the bus, not the trip. The indicator is
  not proof of fare evasion: sensors can miscount and transfers cross buses.
- ASM-10: The FR-30 end-to-end check (full bus still validates) needs 007 on `develop`; until then
  012 proves it adds no input from occupancy to validation, and reports the end-to-end check as
  pending.
