# Feature Specification: Separate Arrival and Departure Times

**Feature Branch**: `001b-arrival-departure`

**Created**: 2026-11-27

**Status**: Draft

**Owner**: Simão Cavaleiro

**Requested by**: André Fonseca Ramos, in issue #64 (2026-11-13), for the passenger web (009)

**Requirements**: FR-01, FR-01.5. Constrained by NFR-02, NFR-03, NFR-11 and FR-44. This is an
additive change to feature 001 (`specs/001-network-and-schedules/`): every 001 requirement stays in
force unless a requirement below names it and says how it is extended. New requirements continue
001's numbering from NET-029.

**Input**: User description: "Feature 001b arrival-departure: an additive change to 001 requested in
issue #64 (FR-01, FR-01.5). Agreed on #64 (14th November): expected_local/expected_at stay the
departure time; StopTime gains arrival_local/arrival_at, null when the source has no arrival time.
Both times are kept from the NeTEx import (ArrivalTime and DepartureTime, each with its own day
offset) through storage to the HTTP contract. The change is additive, so existing consumers keep
working. André asked for these to be specified: the names and meaning of the new fields,
compatibility, how an unknown arrival is shown, the derived timetable, and that a trip's duration uses
the origin's departure and the destination's arrival."

## Clarifications

### Session 2026-11-27

- Q: A passing time with an arrival and no departure, as some NeTEx exports give a trip's last stop:
  what does the departure (`expected_*`) hold there? → A: The arrival at that stop, which the arrival
  fields also hold, and the case is recorded in the source record.

## Context

### Request (issue #64, 2026-11-13)

The passenger web needs to show the departure at the origin and the arrival at the destination
separately, and both times at a stop. The 001 contract exposes one time per stop, `expected_local` and
`expected_at` (the same instant in Lisbon time and in UTC), and the import reads only the NeTEx
`DepartureTime`. André asked for: documented names and meaning, defined compatibility, an explicit
indication when an arrival is unknown, independent day offsets, the derived timetable, and a duration
taken from the origin's departure and the destination's arrival within the same trip. Schema, PDF
precedence, migration and contract design were left to the backend owners.

### Agreed on issue #64 (2026-11-14)

- `expected_local` and `expected_at` stay the departure time.
- Each stop time gains `arrival_local` and `arrival_at`, null when the source has no arrival time.
- The change is additive. The frontend can use "arrival if present, else expected".

### Source facts

`docs/evidence/netex-arrival-departure-audit.md` (2026-11-13) records a read-only audit of the NeTEx
export 001 uses (SHA-1 `2fbe5b570c139580821dd0046ec9d65b8fccd577`): 979 trips and 15,676 passing
times; every passing time has both `ArrivalTime` and `DepartureTime`; all arrival and departure times
and day offsets are equal; 447 passing times carry each day offset. That audit was run in an
AI-assisted session at André's request and has not been repeated by the owner (ASM-31). Future exports
may differ, so equal values MUST NOT be assumed.

The official PDFs publish one time per stop and do not say whether it is an arrival or a departure.
The current snapshot has no time replaced by a PDF and no trip added from the PDFs only.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Passenger sees arrival and departure at each stop (Priority: P1)

A passenger opening a planned trip, or a stop's schedule, sees when the trip is due to arrive at each
stop and when it is due to leave. Where no source publishes an arrival, the answer says the arrival is
unknown, and no time is made up for it.

**Why this priority**: It is the request in issue #64 and the only reason for this feature. The
passenger web (009) is waiting for it.

**Independent Test**: Load a snapshot built from a test NeTEx in which one stop has an arrival before
its departure, one has an arrival on the next calendar date and its departure the same, and one has no
arrival; open the trip and the stop schedules and compare every time with the test source.

**Acceptance Scenarios**:

1. **Given** a stop where the source publishes an arrival of 08:10:00 and a departure of 08:11:30,
   **When** the trip is opened, **Then** that stop shows arrival 08:10:00 and departure 08:11:30.
2. **Given** a stop where the source publishes no arrival, **When** the trip is opened, **Then** the
   arrival is shown as unknown and the departure is shown as published.
3. **Given** a stop whose arrival has day offset 0 at 23:59:40 and whose departure has day offset 1 at
   00:00:20, **When** the trip is opened, **Then** the arrival is on the service date and the departure
   on the next calendar date, each with its real time.
4. **Given** the current NeTEx export, **When** it is loaded, **Then** every stop time shows an arrival
   equal to its departure, because the source publishes them equal.
5. **Given** a stop's schedule for a service date, **When** it is requested, **Then** each listed trip
   shows its arrival and departure at that stop, and the trips keep the order 001 defines.

---

### User Story 2 - Existing consumers keep working (Priority: P1)

Features already built against the 001 contract (passenger web, simulator, live tracking and delays,
occupancy, admin console) keep working without any change on their side.

**Why this priority**: The change is agreed as additive. A consumer broken by it would turn a
requested improvement into a regression across features already merged.

**Independent Test**: Run the 001 contract tests against the new version, unchanged except for the two
fields added to the one `StopTime` literal, and compare the answers for the current snapshot with those
of the previous version, field by field.

**Acceptance Scenarios**:

1. **Given** the current snapshot, **When** any 001 consultation is made before and after this change,
   **Then** every field that existed before has the same value, and only the arrival fields are added.
2. **Given** a consumer that ignores fields it does not know, **When** it reads any answer, **Then** it
   behaves exactly as before.
3. **Given** the current snapshot reloaded after this change, **When** identifiers are compared,
   **Then** no line, stop, variant or planned trip identifier has changed.

---

### User Story 3 - Journey duration uses departure and arrival of the same trip (Priority: P2)

A passenger, or a consumer showing a journey, can calculate how long a trip takes from one stop to a
later stop: from the departure at the first stop to the arrival at the second, within one trip.

**Why this priority**: André named it in issue #64. It depends on User Story 1, and it is wrong only
where arrival and departure differ, which the current data does not have.

**Independent Test**: With the test snapshot of User Story 1, calculate durations between pairs of
stops of one trip under the stated rule and compare them with the published times.

**Acceptance Scenarios**:

1. **Given** a trip departing its origin at 07:20:00 and arriving at its destination at 08:24:00 while
   departing it at 08:25:00, **When** its duration is calculated, **Then** it is 1 hour 4 minutes.
2. **Given** a journey from stop A to a later stop B of the same trip, **When** its duration is
   calculated, **Then** it runs from the departure at A to the arrival at B.
3. **Given** a stop B with an unknown arrival, **When** the duration to B is calculated, **Then** it
   uses B's departure, as agreed on issue #64, and the answer still shows B's arrival as unknown.

---

### User Story 4 - The derived timetable keeps both times (Priority: P2)

The denser demo timetable derived from the official one carries arrivals and departures in the same
form as the official timetable, so the demo and production show the same kind of answer.

**Why this priority**: André named the derived timetable in issue #64, and the demo environment may
run it (001 NET-013). It follows the official data of User Story 1.

**Independent Test**: Derive the timetable from the test snapshot and confirm that each kept trip has
the official times, and each inserted trip has the arrival and departure pattern of the trip it copies.

**Acceptance Scenarios**:

1. **Given** an official trip kept in the derived timetable, **When** it is consulted, **Then** its
   arrivals and departures equal the official ones.
2. **Given** an inserted derived trip, **When** it is consulted, **Then** at each stop the time between
   its arrival and departure, and between stops, equals that of the official trip it copies.
3. **Given** an official trip with an unknown arrival at a stop, **When** a derived trip copies it,
   **Then** the derived trip's arrival there is also unknown.
4. **Given** the derived timetable's density check, **When** it decides whether a trip is under way,
   **Then** the trip runs from its origin's departure to its destination's arrival.

---

### User Story 5 - Reviewer traces each arrival to its source (Priority: P3)

A reviewer can see where arrivals come from and why any arrival is unknown.

**Why this priority**: FR-01.5 and constitution II require it, but passengers can use the times
without it.

**Independent Test**: Open the source record and confirm that it names the arrival source and lists
every case where an arrival is unknown, with its reason.

**Acceptance Scenarios**:

1. **Given** the loaded data, **When** a reviewer opens the source record, **Then** it states that
   arrivals come from the NeTEx `ArrivalTime` and that the PDFs are compared with departures only.
2. **Given** a time replaced by a PDF, or a trip added from the PDFs only, **When** the reviewer opens
   the source record, **Then** each arrival made unknown by it is listed with its reason.

---

### Edge Cases

- Arrival and departure with different day offsets: each is read with its own offset, so a stop can
  arrive before midnight and depart after it.
- Arrival after the departure at the same stop, or before the departure at the previous stop: the
  snapshot is refused by validation, and the report names the trip and the stop.
- A passing time with an arrival and no day offset: the offset is 0, as 001 already does for
  departures.
- A passing time with an arrival and no departure, as some NeTEx exports give a trip's last stop: the
  departure there holds the arrival, the arrival is known, and the case is recorded. The current export
  has no such passing time.
- A passing time with neither time: the input cannot be read, so the build stops with a message that
  says what failed, why and how to fix it (001 NET-006).
- A PDF time replacing a NeTEx departure at a stop (001 NET-006): the NeTEx arrival there is no longer
  consistent with a recorded time, so that arrival is unknown and the case is recorded.
- A trip added from the PDFs only: every arrival on it is unknown.
- An urban first or last trip whose PDF departure replaces the NeTEx one at the first stop: the other
  stops keep both NeTEx times; only the first stop's arrival becomes unknown.
- Clock changes: arrival and departure each follow the 001 rule, local noon of the service date
  minus 12 hours plus the elapsed time (NET-014, the GTFS rule). Instants keep the order and the
  gaps of the elapsed times, so an arrival is never an earlier instant than the departure before
  it, and a duration across the change is the timetable's (2026-03-29: departure 01:55 at A,
  arrival 02:05 at B, 10 minutes). Ordering is checked on elapsed time from the start of the
  service date. (Changed on 2026-11-30 after André's review of #89: under the earlier rule a time in
  the spring gap moved forward by an hour, and that example gave −50 minutes.)
- A new snapshot that changes only arrivals: the trip keeps its identifier and its times are replaced.
- A data store upgraded but not yet loaded with a snapshot carrying arrivals: arrivals are unknown,
  never copied from departures.
- A reader during a load sees all old or all new arrivals and departures, never a mix (001 NET-025).
- A stop that is the destination of some trips and an intermediate stop of others: each trip's stop
  time carries its own arrival and departure; no stop-level value is assumed.

## Requirements *(mandatory)*

### Functional Requirements

**Meaning of the times**

- **NET-029** (FR-01, issue #64): Every stop time of a planned trip MUST hold two scheduled times: the
  departure, which is the time 001 already holds, and the arrival. The departure is when the trip is
  due to leave that stop; the arrival is when it is due to reach it. The arrival MUST be unknown when no
  recorded source publishes an arrival for that trip at that stop, and it MUST NOT be copied from the
  departure, estimated or derived from other stops.
- **NET-030** (FR-01.5, D-15): The NeTEx import MUST read the arrival from `ArrivalTime` with
  `ArrivalDayOffset`, and the departure from `DepartureTime` with `DepartureDayOffset`, each offset
  applied independently and an omitted offset counting as 0. A passing time without `ArrivalTime` MUST
  give an unknown arrival. A passing time with `ArrivalTime` and no `DepartureTime` MUST give a known
  arrival and a departure equal to it, and MUST be recorded in the source record, so that every stop
  keeps a departure as 001 NET-009 requires. A passing time with neither time MUST stop the build as an
  input that cannot be read, with a message that says what failed, why and how to fix it.
- **NET-031** (FR-01.5, D-15, extends NET-006): The comparison with the official PDFs and its
  precedence rule MUST stay as in 001 and MUST apply to departures only; no arrival is compared with
  the PDFs. Where a PDF time replaces a NeTEx departure at a stop, the arrival at that stop MUST be
  unknown. A trip added from the PDFs only MUST have every arrival unknown. Each such case MUST be
  recorded in the source record with its reason.
- **NET-032** (FR-01.2, extends NET-004): Validation MUST confirm that, along every trip, the known
  times taken in the order arrival then departure at each stop, stop by stop, never decrease, counting
  elapsed time across midnight. An unknown arrival is skipped. A snapshot failing this check MUST be
  refused as a whole, with a report that names the trip and the stop and says what failed, why and how
  to fix it.
- **NET-033** (NFR-11, extends NET-014): An arrival MUST be held as a Europe/Lisbon local time of the
  service date, like the departure, and its instant MUST be calculated, stored in UTC and displayed in
  Europe/Lisbon time by the same rules, including the 001 clock-change rule, independently of the
  departure at the same stop.

**Contract**

- **NET-034** (FR-01, NFR-02, issue #64): Every stop time in a consultation answer MUST carry
  `arrival_local` and `arrival_at`, in the same formats as `expected_local` and `expected_at`:
  `arrival_local` with the Europe/Lisbon offset and the real calendar date, and `arrival_at` the same
  instant in UTC. Both fields MUST always be present. An arrival that is unknown under NET-029 MUST be
  shown by both being null, and they MUST never be null one without the other. This applies to every
  answer that has stop times: trips of a line, trips at a stop and a single trip.
- **NET-035** (FR-01, issue #64): `expected_local` and `expected_at` MUST keep their names, formats and
  values, and the contract MUST state that they are the departure, or the arrival where the source
  publishes no departure (NET-030). The order of trips in every answer MUST stay as 001 defines it, on
  `expected_*`.
- **NET-036** (NFR-02): The change MUST be additive: no field is removed, renamed or changes type or
  value; identifiers, availability states, errors and access rules stay as in 001. The contract version
  MUST stay 1, as the 001 versioning rule allows for added fields, and the contract MUST state the rule
  "arrival if known, else the departure" for consumers that want one arrival time per stop.
- **NET-037** (FR-01, issue #64): The contract MUST define the scheduled duration of travel from stop A
  to a later stop B on the same dated trip as the arrival at B minus the departure at A, and the
  duration of a whole trip as its destination's arrival minus its origin's departure. Where the arrival
  at B is unknown, the departure at B MUST be used. A duration MUST never combine times of two trips.
  The duration is calculated by consumers from one trip's stop times and is not a field of the answer.

**Derived timetable**

- **NET-038** (FR-01.5, A-02, extends NET-012): The derived timetable MUST carry arrivals and departures
  in the same form as the official one. An official trip kept in it MUST keep both times. An inserted
  trip MUST take, at each stop, the arrival and departure of the official trip it copies, shifted by the
  same amount, so running and stop times are kept. An unknown arrival on the copied trip MUST stay
  unknown on the inserted trip.
- **NET-039** (FR-01.5, A-02, extends NET-012): Where the derived timetable's method or its density
  check uses the time a trip is under way, or a line's service period, it MUST run from the origin's
  departure to the destination's arrival, using the destination's departure when that arrival is
  unknown.

**Identity, storage and provenance**

- **NET-040** (FR-44, extends NET-021): A change limited to arrivals MUST count as a change of times:
  the planned trip keeps its identifier and its times are replaced. Arrivals MUST NOT take part in
  recognising a planned trip across snapshots.
- **NET-041** (NFR-03, extends NET-025): Upgrading an existing data store MUST keep every stored line,
  stop, variant, planned trip, stop time and identifier. Until a snapshot carrying arrivals is loaded,
  every arrival MUST read as unknown. Loading MUST stay repeatable and all-or-nothing for arrivals as
  for departures.
- **NET-042** (FR-01.5, extends NET-007 and NET-008): The source record MUST state that arrivals come
  from the NeTEx `ArrivalTime` with `ArrivalDayOffset`, and that the PDFs are compared with departures
  only. Each unknown arrival caused by NET-031, and each departure taken from an arrival under NET-030,
  MUST be recorded as a gap.

### Key Entities

- **Stop Time** (extended from 001): one stop of a planned trip, with its position, its departure
  (Europe/Lisbon local time of the service date, always present; the arrival where the source publishes
  no departure) and its arrival (same form, or unknown).
- **Journey duration**: not stored; the time from a departure at one stop to an arrival at a later stop
  of the same dated trip.
- **Source Record** and **Data Gap** (from 001): gain the arrival source statement and the unknown
  arrival cases.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-010**: After loading the current NeTEx snapshot, 100% of official and derived stop times have a
  known arrival equal to their departure, and 0 values of fields that existed in 001 differ from the
  previous version's answers for the same requests.
- **SC-011**: With a test NeTEx in which arrivals and departures differ, including different day
  offsets at one stop and a missing arrival, 100% of arrivals and departures in the answers equal the
  test source's instants, and 0 unknown arrivals are answered with a time.
- **SC-012**: Every invalid ordering named in NET-032 is refused in the failure tests, and the report
  names the trip and the stop in 100% of cases.
- **SC-013**: The 001 contract tests pass unchanged except for the two fields added to the one
  `StopTime` literal, and reloading the current snapshot after the upgrade changes 0 identifiers.
- **SC-014**: 100% of inserted derived trips keep, at every stop, the arrival-to-departure time and the
  running times of the trip they copy, and the SC-008 density result of 001 is the same as before for
  the current data.
- **SC-015**: For the test trips, 100% of durations calculated under NET-037 equal the expected values,
  including one with an unknown destination arrival.
- **SC-016**: 100% of unknown arrivals caused by NET-031, and of departures taken from arrivals under
  NET-030, appear as gaps in the source record.

## Assumptions

Taken from issue #64 and the 001 documents:

- ASM-27 (issue #64, 2026-11-14): the field names, null for an unknown arrival, the departure meaning of
  `expected_*` and the "arrival if present, else expected" fallback were agreed between the owner and
  the requester on issue #64. That agreement is not a review of this spec by the other contract owners
  named in the 001 plan.
- ASM-28: 001 never stated whether `expected_*` was an arrival or a departure; its importer reads
  `DepartureTime`. NET-035 states the existing meaning and changes no value.
- ASM-29: the 001 identifier, availability, error, access, holiday, clock-change and active-timetable
  rules apply unchanged to arrivals.

Made while writing this spec, not confirmed by the team:

- ASM-30: the PDFs publish one time per stop with no label, so they verify departures as in 001 and are
  not used for arrivals. Making an arrival unknown where a PDF replaces a departure (NET-031) avoids
  showing a NeTEx arrival the prevailing source contradicts; the frontend then falls back to the
  departure. No such case exists in the current data.
- ASM-31: the equality of all arrivals and departures in the current export comes from an AI-assisted
  audit at André's request. For the data in use, it is proven by the test of the embedded snapshot
  (SC-010), not by a statement in the source record.
- ASM-32: no duration field is added, because a duration is defined for any pair of stops of a trip and
  can be calculated from that trip's stop times. The stop schedule answer carries only one stop, so it
  is not enough to calculate a duration.
- ASM-33: which time live tracking and delays (004) compare stop events with stays as 004 defines it;
  this feature changes no consumer. Using arrivals for delays, dwell in the simulator (003) or display
  wording in the passenger web (009) belongs to those features and to FR-44.
- ASM-34: the local migration checksum mismatch also raised in issue #64 was answered there and is not
  part of this feature.
- ASM-35: the consumers listed in the 001 plan are told of the added fields before the change merges.
  André reviews the response bodies for 009, as in the 001 plan.
- ASM-36 (Clarifications): at a passing time with no departure, the departure takes the arrival. This
  keeps a time at every stop and needs no consumer change, at the cost that `expected_*` is not
  strictly a departure there; the source record lists every such stop.
