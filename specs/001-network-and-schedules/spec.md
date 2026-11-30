# Feature Specification: Network and Schedules

**Feature Branch**: `001-network-and-schedules`

**Created**: 2026-11-09

**Status**: Draft (awaiting `review-spec` approval)

**Owner**: Simão Cavaleiro

**Requirements**: FR-01, FR-01.1, FR-01.2, FR-01.4, FR-01.5; decisions D-10 and D-15;
assumptions A-01 and A-02. Constrained by NFR-03, NFR-10, NFR-11, NFR-12 and FR-43. The
interactive map (FR-01.3) belongs to feature 009, and staff editing (FR-36) to features 005
and 010.

**Input**: User description: "I am Simão Cavaleiro, owner of this feature. Specify feature
001-network-and-schedules as defined in docs/team-plan.md, covering FR-01, FR-01.1, FR-01.2,
FR-01.4 and FR-01.5. Read AGENTS.md, docs/requirements.md, docs/team-plan.md and pages 7 and 8
of Automated_Software_Development_Project_Complete.v1.0.pdf first. Create the branch
001-network-and-schedules with GitButler (`but`), as the team plan requires, and do not commit
or push. List every assumption explicitly and do not invent facts about the network or
timetables. Stop when the spec is written and show it to me."

## Clarifications

### Session 2026-11-09

- Q: How do the day categories published in the official PDFs, including public holidays, map
  onto FR-01.4's weekday and weekend? → A: Use the day types the PDFs publish, with a holiday
  calendar. This is broader than the wording of FR-01.4.
- Q: Which timetable do passengers consult, and which one generates the planned trips that buses
  run and delays are compared with? → A: One active timetable per environment, set by
  configuration and used by passengers, the simulator and delay calculation, labelled when it
  is derived.
- Q: Which published services are S1, S2, U1, U2 and U3? → A: Map them with the `ref` tags and
  termini of the OpenStreetMap route relations named by the owner, recording OSM as the source of
  the mapping.
- Q: Which holidays count as "Feriados"? → A: National holidays only, with the limitation recorded
  (ASM-22).
- Q: When OpenStreetMap has two positions for the same stop, one per direction, is one position or
  are both stored? → A: One stop per name with one representative coordinate, and each route
  variant also keeps the stop's real position in that direction.
- Q: If the NeTEx is the source, how do passengers see the urban times, of which the PDFs confirm
  only the first and last trip? → A: Concrete trips from the NeTEx, in the same form as suburban
  trips and with no notice to passengers. The source record states that only the first and last
  trips were verified against the PDFs.
- Q: When a new snapshot removes a planned trip already used by passenger subscriptions or history,
  what happens to it? → A: It stays stored with the same identifier, is marked out of service and
  is no longer shown to passengers. A trip whose only change is its times keeps its identifier and
  its times are replaced.
- Q: When a passenger asks for the schedule of a date, is that date the service date of the table
  or the calendar date? → A: The service date. The answer contains that table's trips, with those
  after midnight last and shown with their real time.
- Q: When the NeTEx includes in a variant a stop that the variant's OpenStreetMap relation lacks,
  where does the stop's real position in that direction come from? → A: From another OpenStreetMap
  relation of the same direction, if it lies within the tolerance of the variant's shape, recorded
  in the source record. Without such a position the snapshot is refused.
- Q: When a first or last trip published in the urban PDF differs from the NeTEx by more than 30
  seconds, what happens, given that the PDF publishes only that departure and no other time may be
  estimated? → A: The PDF departure time is used, the NeTEx times are kept for the other stops, a
  warning is printed and the difference is recorded in the source record.
- Q: When a suburban trip has a different stop list, or a stop has a different name, in the PDF and
  the NeTEx, what happens? → A: The NeTEx value is kept, a warning is printed and the difference is
  recorded in the source record.
- Q: When does the tool that builds the snapshot stop, and what checks NET-004? → A: The tool stops
  only when an input cannot be read. Source disagreements never stop it. NET-004 is checked only by
  the system's validation, and an automatic check of the delivered snapshot is the gate. Messages in
  both cases say what failed, why and how to fix it, without needing knowledge of the code.
- Q: How are suburban trips paired between the PDF and the NeTEx? → A: One to one within their group,
  taking the smallest differences first. A pair more than 10 minutes apart counts as only in one
  source. A trip only in the PDFs whose stop list matches no variant is not added, and is warned
  about and recorded.

### Official timetable sources (reviewed 2026-11-09)

Both PDFs were published at https://metromondego.pt/en/travel and are not stored in this
repository. Both state "Desde 10 de setembro 2026" and no end date. Neither states a licence, so
the licence is recorded as "not stated". Both were retrieved on 2026-11-09.

- `Horario_Suburbano_S1S2_10set.pdf` ("Linha Suburbana"): trip-by-trip tables for both directions
  and three day categories, with a time at each stop served.
- `Horario_Urbano_S1S22.pdf` ("Linha Urbana"): six origin and destination pairs (three in each
  direction) and three day categories, with first trip, last trip and intervals per time band
  only. It lists no intermediate stops and no times at stops.

### OpenStreetMap line mapping (consulted 2026-11-09)

The source of this mapping is OpenStreetMap, retrieved through its public API on 2026-11-09. The
API states the licence as ODbL 1.0 and the attribution as "OpenStreetMap and contributors". The
NeTEx dataset below names the same five lines with the same termini.

| Line | Termini | OSM relations | Published service |
| --- | --- | --- | --- |
| S1 | Coimbra B and Serpins | 21240141, 21240142 | Linha Suburbana, trips with a Coimbra B end |
| S2 | República and Serpins | 21418635, 21418636 | Linha Suburbana, trips with a República end |
| U1 | Coimbra B and Vale das Flores | 21409151, 19653947 | Linha Urbana, Coimbra B / Vale das Flores |
| U2 | República and Vale das Flores | 21409406, 21409407 | Linha Urbana, República / Vale das Flores |
| U3 | Coimbra B and República | 21417392, 21417393 | Linha Urbana, República / Coimbra B |

### NeTEx timetable source (reviewed 2026-11-09)

The team approved this source and its precedence rule, and D-15 and FR-01.5 in
`docs/requirements.md` were changed accordingly (ASM-25).

The dataset is "METRO MONDEGO NETEX", https://dados.gov.pt/datasets/metro-mondego-netex, published
by AGIT with Metro Mondego as creator, under CC BY 4.0. It was retrieved on 2026-11-09 as
`metro-mondego-netex.zip` (SHA-1 `2fbe5b570c139580821dd0046ec9d65b8fccd577`), exported on
2026-10-21. Its calendar ends on 2026-12-31.

- The NeTEx is the source of stop order, trips and times at stops. The official PDFs verify it.
- Where the NeTEx and the PDFs differ, the PDFs prevail, with two exceptions. The interval ranges in
  the urban PDF are excluded, because they appear to describe the shared corridor and not each line.
  Time differences of up to 30 seconds count as agreement. NET-006 states the case where the PDF
  cannot be applied.
- For stop order, the NeTEx prevails over OpenStreetMap.
- OpenStreetMap stays the source of coordinates and shapes.

| Difference found on 2026-11-09 | Outcome |
| --- | --- |
| The NeTEx runs working-day service on 5 October, 1 December, 8 December and 25 December | PDFs prevail: Sundays and holidays timetable |
| The NeTEx gives Alto de São João times on all 214 suburban trips | PDF prevails: a gap (ASM-20) |
| The NeTEx Saturday calendar starts on 2026-06-13, before the PDFs' 2026-09-10 | PDFs prevail: valid from 2026-09-10 |
| The NeTEx calendar ends on 2026-12-31, and the PDFs publish no end date | PDFs prevail: no end date |
| The NeTEx times have seconds, and all 6414 suburban times are within 30 seconds of the PDF | Agreement: the NeTEx time is kept |
| The NeTEx includes Solum on U1 Vale das Flores to Coimbra B, and OSM relation 19653947 does not | NeTEx order prevails, with the position from the same-direction S1, S2 and U2 relations |
| The NeTEx lists Câmara, Mercado and República once per direction | One stop each (NET-003) |

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Teams receive the real network geometry (Priority: P1)

The people building the bus simulator and the passenger map receive, for all five Metrobus
lines, the ordered stops from the NeTEx and the coordinates of each stop and the route shape from
OpenStreetMap, all checked before use. This is delivered before the timetables are ready.

**Why this priority**: This is unblocker U1 in `docs/team-plan.md`. Features 003 and 009a
cannot build on real routes without it, and the plan ranks it above complete timetables.

**Independent Test**: Load the network snapshot with no timetable present, run the data
validation, and confirm that all five lines have ordered stops, coordinates and shapes.

**Acceptance Scenarios**:

1. **Given** the network snapshot, **When** it is loaded, **Then** exactly the lines Suburbano 1,
   Suburbano 2, Urbano 1, Urbano 2 and Urbano 3 exist, each with ordered stops and a shape.
2. **Given** a snapshot with a stop lacking coordinates, or with stops out of order along the
   shape, **When** it is loaded, **Then** the whole snapshot is refused and the report names
   each problem.
3. **Given** no timetable has been loaded yet, **When** a consumer asks for shapes and stop
   coordinates, **Then** they are served.

---

### User Story 2 - Passenger consults lines and their stops (Priority: P1)

Without an account, a passenger sees the lines of the network, the ordered stops of each line,
and which lines serve a given stop.

**Why this priority**: It is the first half of FR-01 and the base of every passenger page.

**Independent Test**: With no session, request the lines, one line and the stops, and compare
the answers with the loaded snapshot.

**Acceptance Scenarios**:

1. **Given** the loaded network, **When** an anonymous passenger asks for the lines, **Then**
   the five lines are returned.
2. **Given** a line, **When** a passenger opens it, **Then** its stops appear in travel order
   for each direction or variant the sources define.
3. **Given** a stop served by several lines, **When** a passenger opens it, **Then** all those
   lines are listed and the stop appears once.
4. **Given** an unknown line or stop, **When** it is requested, **Then** the answer says it
   does not exist.

---

### User Story 3 - Passenger consults schedules and planned trips (Priority: P1)

A passenger picks a line or a stop and a date and sees the planned trips of that day, with the
expected time at each stop, according to the day type of that date.

**Why this priority**: It completes FR-01 and FR-01.4. Features 003 and 004 depend on planned
trips and their expected times to run buses and calculate delays.

**Independent Test**: Load a timetable with different trips per day type, query one date of each
type and one public holiday, and confirm that each returns only its own trips.

**Acceptance Scenarios**:

1. **Given** a timetable for each day type, **When** a passenger asks for a line on a working day,
   a Saturday and a Sunday, **Then** each answer contains the trips of that day type only.
2. **Given** a public holiday in the holiday calendar that falls on a working day or a Saturday,
   **When** a passenger asks for that date, **Then** the Sundays and holidays trips are returned.
3. **Given** a table that lists a trip departing after midnight, **When** a passenger asks for the
   service date of that table, **Then** the trip is included and shown with its real calendar time.
4. **Given** a planned trip, **When** it is opened, **Then** it shows an expected time at every
   stop it serves, in travel order, in Europe/Lisbon time.
5. **Given** a stop and a date, **When** a passenger asks for its schedule, **Then** the planned
   trips serving it are listed by expected time, with their line and direction or variant.
6. **Given** a date on which a line has no planned trips, **When** it is requested, **Then** the
   answer says there is no service, which is distinct from an error.
7. **Given** a line whose timetable is missing from the sources, or a date before the timetable's
   valid-from date, **When** its schedule is requested, **Then** the answer says no timetable is
   available.

---

### User Story 4 - Reviewer traces the data to its sources (Priority: P2)

A reviewer can establish where each dataset came from, when it was captured, under which
licence, and which values were published or derived.

**Why this priority**: FR-01.5 and constitution II require it, and it protects the team from
presenting invented data as real. Passengers can browse without it, so it follows the P1
stories.

**Independent Test**: Take any line, stop or timetable and follow it to a source record entry;
compare a sample of times with the official PDF.

**Acceptance Scenarios**:

1. **Given** the loaded data, **When** a reviewer opens the source record, **Then** every dataset
   has its source, snapshot date, licence and author.
2. **Given** a source that states no licence, **When** it is recorded, **Then** the licence reads
   "not stated" rather than an assumed value.
3. **Given** an urban timetable, **When** a reviewer opens its source record, **Then** it states
   that only the first and last trips could be verified against the official PDFs.
4. **Given** something a source does not provide, **When** the data is prepared, **Then** it is
   listed as a gap and no value is made up for it.

---

### User Story 5 - The demo shows buses moving under a labelled timetable (Priority: P2)

For the demonstration, a denser timetable is derived from the official one, so that buses can be
seen moving during a short demo. It is always identified as derived and never as the operator's
timetable.

**Why this priority**: FR-01.5 and A-02 require it, but it depends on the official timetable
from User Story 3.

**Independent Test**: Generate the derived timetable from the official one, check its density
over 10-minute windows, and confirm that every exposure of it carries the derived label.

**Acceptance Scenarios**:

1. **Given** an official timetable, **When** the demo timetable is derived, **Then** it keeps the
   same lines and stop sequences, and the method is recorded in the source record.
2. **Given** a derived timetable, **When** any of its trips is consulted, **Then** the answer
   identifies it as derived.
3. **Given** a derived timetable, **When** any 10-minute window of its service period is examined,
   **Then** each line that has a derived timetable has at least one trip under way, and the
   derived timetable has more trips than the official one for the same line and day type.
4. **Given** an environment configured with one active timetable, **When** passengers, the
   simulator and delay calculation use planned trips there, **Then** all of them use that
   timetable, and the other one is not offered to passengers.

---

### Edge Cases

- A trip listed in a day category's table belongs to that table's service date, even if it departs
  or ends after midnight on the next calendar date, and even if that next date has another day
  type. A consultation for a date returns it only for its service date, last in the answer. The
  official tables contain trips that depart after midnight.
- Clock changes: every instant counts from local noon of the service date minus 12 hours (NET-014,
  the GTFS rule), so each hour of timetable time is one real hour and a later time of a trip is
  never an earlier instant. On a change date, times before the change are therefore an hour off
  the wall clock: on the spring date 01:55 is 00:55 WET, and on the autumn date 00:30 is 01:30
  WEST. A trip of the day before that runs past midnight counts from that day's noon, so it crosses
  the change in real time. The official Saturday tables run past 01:00, so these cases occur.
  (Changed on 2026-11-30 after André's review of #89: the earlier rule moved a time in the spring
  gap forward by an hour and gave a negative duration between two stops.)
- A date at the boundary between day types, evaluated in Europe/Lisbon time and not in UTC.
- A public holiday on a working day or a Saturday uses the Sundays and holidays timetable, even
  where the NeTEx calendar assigns it another service.
- An invalid date is refused with a reason. A date before the valid-from date has no timetable
  available. Any later valid date is answered, because the PDFs publish no end date and prevail over
  the NeTEx calendar, which ends on 2026-12-31.
- A stop printed in the PDF with no times on any trip and absent from the line's OSM relations
  (Alto de São João in the suburban PDF): recorded as a gap, part of no variant, with no times or
  coordinate made up, even though the NeTEx gives it times.
- A source whose headline intervals differ from its own tables: the tables prevail and the
  difference is recorded in the source record.
- OpenStreetMap and the NeTEx disagree on the sequence of a stop: the NeTEx prevails and the
  difference is recorded in the source record.
- The sources disagree on the name of a stop: the NeTEx name is kept, a warning is printed and the
  difference is recorded in the source record.
- A stop in a variant is missing from that variant's OpenStreetMap relation: its position comes from
  another OpenStreetMap relation of the same direction, within the tolerance of the variant's shape,
  and is recorded in the source record. Without such a position the snapshot is refused and no
  coordinate is made up.
- OpenStreetMap has a stop that the NeTEx and the PDFs do not: recorded as a gap.
- A route shape that does not pass near one of its stops: refused by validation.
- A trip whose times decrease along its stops: refused by validation.
- The same snapshot loaded twice, or loaded by two processes at once: no duplicates, and
  identifiers do not change.
- A new snapshot no longer contains a planned trip: the trip stays stored with its identifier and is
  marked out of service, so subscriptions and history that use it remain valid.
- A load that crashes or fails halfway: the previous data stays complete and a retry succeeds.
- A passenger reads while a new snapshot is being loaded: the answer is entirely old or entirely
  new.
- The data store is unavailable: the answer says temporarily unavailable, and never returns an
  empty list that would read as "no service".
- The data store does not answer in time: the answer says temporarily unavailable.
- The data store comes back after an outage: consultation resumes without restarting the service.
- Notifications, telemetry or payment are down: browsing is unaffected.
- The real network changes after the snapshot date (A-01): the system keeps showing the snapshot,
  and the source record states its date.

## Requirements *(mandatory)*

### Functional Requirements

**Network model**

- **NET-001** (FR-01.1, D-10): The system MUST model the real Coimbra Metrobus (Sistema de
  Mobilidade do Mondego): exactly the lines Suburbano 1, Suburbano 2, Urbano 1, Urbano 2 and
  Urbano 3, and their stations as found in the recorded sources. It MUST NOT contain a line,
  station or connection that the recorded sources do not support. The published services MUST be
  assigned to the five lines as in the OpenStreetMap line mapping above, and the source record MUST
  name OpenStreetMap as the source of that mapping.
- **NET-002** (FR-01, Brief p.7): Each line MUST have one or more route variants, each an ordered
  sequence of stops. Opposite directions, and trips of one line with a different origin or terminus,
  are separate variants. How many variants a line has comes from the sources. Trips the suburban PDF
  publishes as starting or ending at Corvo or Lousã - Estação are variants of S1 or S2.
- **NET-003** (FR-01.2, Clarifications): The system MUST store one representative coordinate for
  each stop and a route shape for each route variant. Each route variant MUST also keep the stop's
  real position in that variant's direction. Where the variant's own OpenStreetMap relation lacks the
  stop, that position MUST come from another OpenStreetMap relation of the same direction, MUST lie
  within the tolerance of the variant's shape and MUST be recorded in the source record; without such
  a position the snapshot MUST be refused. A station served by several lines, or listed once per
  direction in OpenStreetMap or the NeTEx, MUST be one stop.
- **NET-004** (FR-01.2): Before data is accepted, validation MUST confirm that: all five lines are
  present; every variant has at least two stops in a gap-free order and a route shape; coordinates are valid and
  inside the area declared in the source record; each stop's position in a variant lies within a stated
  tolerance of that variant's shape; stops occur along the shape in sequence order; expected times never decrease along a trip,
  counting elapsed time across midnight; and each trip follows an existing variant. A snapshot failing any check MUST be refused as a
  whole, with a report naming every problem. Each problem MUST say what failed, why and how to fix
  it, without needing knowledge of the code.

**Sources and provenance**

- **NET-005** (FR-01.5, D-15, ASM-25): Stop coordinates and route shapes MUST come from
  OpenStreetMap. Stop order MUST come from the NeTEx, which prevails over OpenStreetMap.
- **NET-006** (FR-01.5, D-15, ASM-25): Official timetables MUST come from the Metro Mondego NeTEx
  dataset and MUST be verified against the operator's published PDFs. Where the two differ, the PDFs
  prevail, with two exceptions: the interval ranges in the urban PDF are not compared, and a time
  difference of up to 30 seconds counts as agreement and keeps the NeTEx time. Every difference MUST
  be recorded in the source record. Where a PDF's headline intervals differ from its tables, the
  tables prevail. When a first or last trip the urban PDF publishes differs from the NeTEx by more
  than 30 seconds, the PDF departure time MUST be used and the NeTEx times MUST be kept for the other
  stops. A stop list the NeTEx does not support is the one case where the PDF cannot be applied: a
  suburban trip with a different stop list MUST keep the NeTEx stop list, and a trip only in the PDFs
  whose stop list matches no variant MUST NOT be added. A disagreement between sources MUST NOT stop the snapshot build:
  it MUST produce a clear warning and be recorded in the source record. The build MUST stop only when
  an input cannot be read, with a message that says what failed, why and how to fix it, without
  needing knowledge of the code. A result invalid under NET-004 is refused by validation, not by the
  build.
- **NET-007** (FR-01.5): A source record MUST state, for each dataset: the source identification,
  the snapshot or retrieval date, the licence as stated by the source (or "not stated"), who
  prepared it and, for derived data, the method. Any attribution a recorded licence
  requires MUST be available to components that display the data.
- **NET-008** (FR-01.5, constitution II): Anything the sources do not provide MUST be recorded as a
  gap and MUST NOT be filled with an invented value. A line with no available timetable MUST remain
  consultable and MUST be reported as having no timetable. A stop that a source lists without any
  times MUST have no planned trips.

**Timetables**

- **NET-009** (FR-01, Brief p.7): Every planned trip MUST have an expected time at every stop it
  serves, as the recorded sources publish it: the NeTEx, or the PDFs where NET-006 applies. No time
  is estimated.
- **NET-010** (FR-01.4, Clarifications): Timetables MUST vary by the day types the official PDFs
  publish: working days (Dias Úteis), Saturdays (Sábados), and Sundays and holidays (Domingos e
  Feriados). A date in the holiday calendar MUST use the Sundays and holidays timetable, whatever
  its weekday. The day type of a date MUST be evaluated in Europe/Lisbon time. The holiday calendar
  MUST contain national public holidays only and MUST be recorded with its source and that
  limitation.
- **NET-011** (FR-01.4, Clarifications): Urban timetables MUST be the concrete trips the NeTEx
  publishes, in the same form as suburban timetables and with no notice to passengers about their
  origin. The first and last trips the urban PDF publishes MUST be verified against them under
  NET-006, and the source record MUST state that only those trips could be verified. FR-01.4 allows
  simplified timetables, and this feature does not need them.
- **NET-012** (FR-01.5, A-02): The system MUST provide a denser demo timetable derived from the
  official one, with the same lines and stop sequences and more trips than the official one for the
  same line and day type, labelled as derived wherever it is exposed and dense enough to show moving
  buses within a 10-minute demo.
- **NET-013** (FR-01, FR-01.5, Clarifications): Each environment MUST have exactly one active
  timetable, official or derived, set by configuration. Passengers, the planned trips that buses run
  and delay comparison MUST all use the active timetable. The official timetable MUST stay stored
  and traceable when the derived one is active.
- **NET-014** (NFR-11): Timetable times MUST be held as Europe/Lisbon local times of a service date.
  Every concrete instant calculated from them MUST be stored in UTC and displayed in Europe/Lisbon
  time. The instant of a time is local noon of the service date minus 12 hours, plus the time's
  elapsed seconds (the GTFS rule), so times along a trip never go backwards across a clock change.
  Timetables MUST NOT rely on an accelerated clock. A trip MUST belong to the service date of
  the day-type table that lists it, including when it departs after midnight.
- **NET-028** (FR-01.5, A-01): A timetable MUST hold the valid-from date the official PDFs publish,
  even where the NeTEx calendar starts earlier. A date before it MUST be answered as having no
  timetable available.

**Consultation**

- **NET-015** (FR-01): Passengers MUST be able to list the lines, and to see a line with its
  variants, ordered stops and route shapes.
- **NET-016** (FR-01): Passengers MUST be able to list the stops, with their coordinates and the
  lines serving each one.
- **NET-017** (FR-01, FR-01.4, Clarifications): Passengers MUST be able to see, for a line and a
  date, the planned trips of that date's day type with the expected time at each stop. A date in a
  consultation MUST mean a service date, so the answer contains the trips of that date's table,
  including those after midnight.
- **NET-018** (FR-01, FR-01.4, Clarifications): Passengers MUST be able to see, for a stop and a
  service date, the planned trips serving it, ordered by time elapsed from the start of that service
  date, so that trips after midnight come last and are shown with their real time.
- **NET-019** (FR-43): All consultation in this feature MUST be read-only and available without an
  account, as the feature 002 access matrix declares.
- **NET-020**: Answers MUST distinguish between: does not exist, invalid request, no service on that
  date, no timetable available, and temporarily unavailable.

**Contracts and delivery**

- **NET-021** (FR-09, FR-32, FR-44, FR-45 interface, Clarifications): Lines, stops, variants and
  planned trips MUST have stable identifiers that are kept across reloads of unchanged data. A
  planned trip that a new snapshot removes MUST stay stored with its identifier, marked as out of
  service, and MUST NOT be shown to passengers. A planned trip whose only change is its times MUST
  keep its identifier, and its times MUST be replaced. A trip on a specific date MUST be identifiable
  from its planned trip and service date, for use by features 003, 004, 008 and 012.
- **NET-022** (NFR-02, constitution III): The consultation interface and the identifiers MUST be
  published as a versioned contract, with contract tests, before other features code against them.
- **NET-023** (FR-01.2, unblocker U1): Stop coordinates and route shapes for all five lines MUST be
  deliverable before the timetables are complete.

**Failure behaviour**

- **NET-024** (NFR-10): Consultation MUST keep working while notifications, telemetry or payment are
  down.
- **NET-025** (NFR-03, constitution IV): Loading a snapshot MUST be repeatable and all-or-nothing:
  loading the same data again or concurrently creates no duplicates, a failed or interrupted load
  leaves the previous data intact and can be retried, and readers never see a mix of two snapshots.
  A load that cannot reach the data store MUST keep retrying until it can. A load that exceeds the
  time limit stated in the plan MUST be abandoned without changing the data, and retried.
- **NET-026** (NFR-03): When the network data cannot be reached, consultation MUST report temporary
  unavailability and MUST NOT present an empty result as an absence of service. A read that exceeds
  the time limit stated in the plan MUST be reported the same way. Consultation MUST resume when the
  data store returns, without restarting the service.
- **NET-027** (NFR-12): Consultation MUST meet the target of 95% of reads within 500 ms at the load
  defined in NFR-12.

### Key Entities

- **Line**: a named service of the network; has one or more route variants. Display colour is not an
  official attribute unless a source provides it.
- **Route Variant**: one way of running a line (for example one direction); an ordered sequence of
  stops, the real position of each stop in that direction, and one route shape.
- **Stop**: a station with a name and one representative coordinate; can belong to several lines.
  "Stop" and "station" mean the same thing in this feature.
- **Route Shape**: the path a variant follows on the map.
- **Day Type**: the category of a date that selects a timetable (working days, Saturdays, Sundays
  and holidays).
- **Holiday Calendar**: the dates treated as holidays, with its source.
- **Timetable**: the planned trips for a line and day type, with a kind (official or derived), a
  valid-from date and a link to its source record. One timetable is active per environment.
- **Planned Trip**: a recurring trip in a timetable, following one variant; either in service or out
  of service.
- **Stop Time**: the expected local time of a planned trip at one stop.
- **Dated Trip**: a planned trip on a specific service date; what buses, delays and occupancy refer
  to.
- **Source Record**: the provenance of a dataset: source, date, licence, author and method.
- **Data Gap**: something the sources do not provide or on which they disagree, and how it was
  handled.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: All 5 lines load with ordered stops, coordinates and shapes, and validation reports 0
  errors.
- **SC-002**: Every kind of invalid data named in NET-004 is refused in the failure tests, and the
  report names the offending item and says what failed, why and how to fix it in 100% of cases.
- **SC-003**: The full comparison with the official PDFs is the automated one. It covers every
  suburban time and every first and last trip the urban PDF publishes, and records 0 differences
  above 30 seconds, other than those NET-006 keeps and the source record lists. In addition, a
  person, not the AI, who may be the feature owner, does a small spot check against the official
  PDFs: for each of the 5 lines and 3 day types, the first departure; and for S1 and S2, on each day
  type, the arrival of one trip from the middle of the table that ends before Serpins, or the
  nearest available trip if there is none. The spot check finds 0 differences above 30 seconds,
  other than those same ones.
- **SC-004**: 100% of datasets have a complete source record, and 100% of consultation answers that
  use a derived timetable carry the derived label.
- **SC-005**: In the schedule query tests, 100% of working-day, Saturday, Sunday and holiday dates
  return only their day type's trips, including dates on both sides of each clock change and trips
  listed after midnight.
- **SC-006**: Loading the same snapshot twice, and loading it concurrently, creates 0 duplicates and
  changes 0 identifiers; a load interrupted halfway leaves 100% of the previous data consultable; a
  snapshot that removes planned trips or changes only their times changes 0 of their identifiers.
- **SC-007**: With notifications, telemetry and payment stopped, 100% of consultation requests
  succeed in the component-down tests.
- **SC-008**: In every 10-minute window of the derived timetable's service period, each line that
  has a derived timetable has at least one trip under way, and 100% of derived timetables have more
  trips than their official timetable for the same line and day type.
- **SC-009**: 95% of consultation reads complete within 500 ms at the NFR-12 load. (Measured by
  feature 015's load test; until then it is reported as not measured.)

## Assumptions

Still unknown and deliberately not stated in this spec: the reason Alto de São João has no service
in the PDF, and what the urban interval ranges describe. Urban times between the first and last trip
cannot be checked against the PDFs. Stop coordinates and shape geometry are available in the OSM
relations but have not been validated against NET-004.

Taken from the project documents:

- ASM-01 (A-01): The data is a snapshot of a stated date, and the real network is still changing.
- ASM-02 (A-02): There is a single timezone, Europe/Lisbon, and the seeded demo timetable is dense
  enough to show moving buses within a 10-minute demo.
- ASM-03 (FR-01.4): Timetables may be simplified to regular headways.
- ASM-04 (feature 002 matrix): Network consultation is public.
- ASM-05 (team plan): Depends on no other feature. Needed by 003, 004, 009 and 010. Unblocker U1
  depends on this feature's geometry.
- ASM-25 (D-15, FR-01.5): The NeTEx is the timetable source, under the precedence rule in the NeTEx
  section above. Approved by all team members on 2026-11-09 (source: team chat; owner: Simão
  Cavaleiro, as proposer; affects D-15 and FR-01.5). D-15 and FR-01.5 in `docs/requirements.md` were
  changed accordingly.

Made while writing this spec, not confirmed by the team:

- ASM-06: FR-01.2's "each line's route shape" is read as one shape per route variant, because the
  PDFs publish opposite directions and trips with different origins and termini.
- ASM-07: A stop is one named station with one representative coordinate, as FR-01.2 states. The OSM
  relations map separate stop positions per direction for 35 of the 36 named stops, and those
  positions are kept per variant (NET-003). The plan chooses how the representative coordinate is
  obtained, and the choice is recorded in the source record.
- ASM-08: No expected time is estimated (NET-009), because the NeTEx publishes a time at every stop
  of every trip and the suburban PDF at every stop served.
- ASM-09: NFR-11's "store all times in UTC" applies to concrete instants. Recurring timetable times
  are held as Europe/Lisbon local times, because a fixed UTC value would shift by an hour at each
  clock change.
- ASM-10: A trip belongs to the service date of the table that lists it, because the PDFs print
  departures after midnight at the end of a day category's table. The clock-change rule in Edge
  Cases is not stated in any source.
- ASM-11: The derived timetable keeps the official service period and shortens the interval between
  trips. Its exact method is decided in the plan and recorded in the source record. Because there is
  no accelerated clock, a demo outside that period shows no running buses.
- ASM-12: A-02's "dense enough" is read as at least one trip under way per line in every 10-minute
  window of the service period, plus more trips than the official timetable (SC-008). The first
  condition alone could already be met by the official timetable.
- ASM-13: A timetable is valid from its published date with no end date, because the PDFs state only
  "Desde 10 de setembro 2026" and prevail over the NeTEx calendar, which ends on 2026-12-31. Seasonal
  variants are out of scope, because neither PDF publishes any.
- ASM-14: Data enters the system only through a reproducible load of the recorded snapshot in this
  feature. Staff editing is FR-36, and overwrite-on-edit (FR-44) applies then.
- ASM-15: The line colours already in the repository are project placeholders. The NeTEx publishes a
  colour for each line, and the plan decides whether to adopt them. The line abbreviations are the
  OSM `ref` values, and the NeTEx uses the same ones.
- ASM-16: The position tolerance and the area used by NET-004 are set in the plan, from the data,
  and written in the source record.
- ASM-17: Delays, cancellations and diversions (FR-02) are shown by features 004 and 005 on top of
  this planned data; this feature exposes only planned information.
- ASM-18: Three day types, as answered in Clarifications, are broader than the "weekday/weekend"
  wording of FR-01.4. FR-01.4 in `docs/requirements.md` has not been changed.
- ASM-19: The urban stop sequences and times at stops come from the NeTEx, because the urban PDF
  lists neither. The urban PDF's interval ranges appear to describe the shared corridor and not each
  line: intervals per line in the NeTEx are wider, and combined at shared stops they match the ranges.
  No source states this.
- ASM-20: Alto de São João is printed greyed out with no times on any trip of the suburban PDF, which
  gives no reason, and it is absent from the S1 and S2 OSM relations. The NeTEx gives it times, and
  the PDF prevails. It is recorded as a gap and belongs to no variant until the PDF shows service
  there.
- ASM-21: The official PDFs stay outside the repository. The source record identifies them by URL,
  file name and valid-from date, so a reviewer obtains them from the operator or the owner.
- ASM-22: Only national public holidays use the Sundays and holidays timetable. On a municipal
  holiday the system shows that date's normal day type, even if the operator runs a different
  service, because the PDFs do not say which holidays count.
- ASM-23: The Corvo and Lousã - Estação short trips have no OSM relation of their own. They use the
  stop order the NeTEx publishes and the matching part of the shape of the S1 or S2 relation.
- ASM-24: OSM supplies the line mapping (NET-001), coordinates and shapes. Service times and days
  come from the NeTEx verified against the PDFs and never from OSM tags, because some relation tags
  disagree with them (for example `opening_hours` and `duration`).
- ASM-26: The plan decides how a planned trip is recognised across snapshots. It is not known whether
  the NeTEx trip identifiers stay the same between exports with different content.
