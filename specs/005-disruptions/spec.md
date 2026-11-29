# Feature Specification: Disruptions and Network Editing

**Feature Branch**: `005-disruptions`

**Created**: 2026-11-28

**Status**: Draft, clarified 2026-11-28, spec review changes 2026-11-29 (awaiting `review-spec`
approval)

**Owner**: Simão Cavaleiro

**Requirements**: FR-02, FR-14, FR-37 (team plan, feature 005) and FR-36, which the owner decided to
include in 005; decision D-07. Constrained by FR-08, FR-34, FR-41, FR-43, FR-44, FR-45, NFR-02,
NFR-03, NFR-09, NFR-10, NFR-11 and NFR-13. The delay itself comes from 004 (FR-10); notifying
passengers belongs to 008 (FR-34); the admin pages belong to 010 (FR-36, FR-37) and the passenger
pages to 009 (FR-02).

**Input**: User description: "Feature 005 disruptions, as in docs/team-plan.md (FR-02, FR-14,
FR-37), plus FR-36, which the owner decided to include. Owner decisions: an automatic disruption
opens when a trip's delay exceeds 5 minutes and closes at 5 minutes or less (004 spec ASM-12);
DisruptionChanged behaves as the owner answered in his review comment on PR #83 (26th November). Not
on main yet: 004's documents (origin/004-live-tracking-delays); 001b (PR #89), which adds arrival
times to stop times."

## Clarifications

### Session 2026-11-28

- Q: When a new network snapshot is loaded after staff edits, what happens to the edits? → A: The
  snapshot replaces the items it contains, including those staff edited; items created by staff
  stay (they are not retired as absent from the snapshot). Lost edits remain in the audit log.
  Answered by Simão (owner).
- Q: How is an automatic close damped so a delay crossing the threshold does not open and close the
  disruption at every stop? → A: A hold. The close is published only if the delay stays at 5
  minutes or less, or the trip stays ended, for the hold time; a new crossing or reactivation within
  the hold cancels the close and publishes nothing; reaching the last stop closes at once. The hold
  is 5 minutes and configurable. Answered by Simão (owner), with the justification in DIS-004.
- Q: What is in an automatic disruption's scope? → A: Only the trip (its planned trip id); the line
  is not added. Line-wide problems are operator disruptions. Answered by Simão (owner).

### Session 2026-11-29 (spec review)

Decisions by Simão (owner) at spec review:

- Only an operator dismissal stops new automatic disruptions for that dated trip; an operator close
  does not. There is at most one open automatic disruption per dated trip, and a later crossing
  after an operator close opens a new automatic disruption. While an automatic disruption that an
  operator took over (edited or extended) is still active, no new automatic disruption opens for
  that trip (DIS-003, DIS-010, ASM-04). Corrected the same day: an earlier version of this entry
  also let a crossing after a takeover open a new one; the owner decided only about an operator
  close.
- After an automatic close (hold completed), a new crossing reopens the same disruption, as DIS-003
  states. Confirmed by Simão (owner).
- `DisruptionChanged` gains optional `starts_at` and `ends_at`, the disruption's period. The change
  is additive under the contracts rule (`crates/contracts/src/lib.rs`: new fields are optional, the
  version is bumped only for breaking changes), so the version stays 1. 008 (Ivo) is told in the 005
  pull request (DIS-015, DIS-016, ASM-06). This supersedes "the event shape stays as it is" in owner
  answer 1 below for these two fields only.
- ASM-08 (001 answers unchanged) stays as written, to confirm with André (009) in the PR review.
- A retired network item is not required to be restorable (NED-002).
- SC-002 keeps 10 seconds as an illustrative target by analogy with D-18.
- Q: Can staff edits (FR-36) create and retire lines and stations, given NET-001's "exactly the five
  lines" and no items the sources do not support? → A: Yes. NET-001 and NET-004's "all five lines
  are present" apply only to the snapshot load; staff may create and retire lines and stations;
  every other NET-004 and 001b check applies to every edit. Answered by Simão (owner).
- Q: Does a trip already covered by an active operator disruption also open an automatic disruption
  when its delay exceeds 5 minutes? → A: Not when the operator disruption has that trip in its scope
  (planned trip id) and is a cancellation or a delay; a diversion or "other" on the trip, or an
  operator disruption only on its line or a stop, still lets the automatic delay disruption open,
  because it adds the delay. Answered by Simão (owner).
- Q: In the passenger list, does a stop filter show only disruptions naming that stop, or also those
  of the lines and trips that serve it? → A: The related ones too. A stop shows disruptions of the
  stop, of the lines serving it and of the planned trips calling at it; a line shows those of the
  line, its stops and its trips; a trip shows those of the trip, its line and its stops. 008's exact
  matching is unchanged. Answered by Simão (owner).
- Q: Can an operator reactivate a dismissed disruption, or is a dismissal final? → A: Final. A
  dismissed disruption cannot be edited or reactivated; the operator creates a new one if needed,
  and the dated trip stays blocked for automatic disruptions. Answered by Simão (owner).
- Q: How does the system show that automatic disruption processing is behind or stopped? → A:
  Readiness (`/readyz`) is unchanged. Staff see when the last feed entry was processed and how far
  behind processing is, and each processing failure is logged. The passenger list also says that
  automatic disruptions may be out of date while processing is behind or stopped, so passengers do
  not trust an empty list. Answered by Simão (owner).

Decisions by Simão (owner) after the clarification questions:

- When an operator cancellation or delay disruption on a trip becomes active while that trip has an
  open automatic disruption, the automatic one closes; the operator's disruption replaces it
  (DIS-028).
- Confirmed: an operator disruption that has not started or has ended does not block automatic
  disruptions (DIS-026).
- The passenger-facing wording of automatic disruptions belongs to the passenger web (009), built
  from the structured fields (kind, source, period, scope); any description the backend generates is
  in English, like the API's other messages (ASM-07, DIS-020). To confirm with André (009) in the PR
  review.

Decisions by Simão (owner) at analysis (`/speckit-analyze`, 2026-11-29):

- Reactivating a closed automatic disruption is refused while a newer automatic disruption is open
  for the same dated trip, with a `409` that names the newer one (DIS-009, Story 3 scenario 7).
- A reopen sets the period start to the reopen time and clears the period end; the earlier period
  stays in the disruption's history (DIS-016).
- A trip that ended by silence or by its vehicle moving on counts as having an unknown delay for
  DIS-003, so a reactivation above 300 seconds after the close is a crossing and reopens the
  automatic disruption; the dismissal block and DIS-026 still apply (DIS-003, edge case "Trip ended
  by silence or by its vehicle moving on"). Decided after implementation of Phases 1 to 4.

## Owner decisions this spec builds on

- **Open and close rule** (004 spec ASM-12, agreed by Simão as owner): an automatic disruption opens
  when a dated trip's current delay exceeds 5 minutes (more than 300 seconds) and closes when it
  returns to 5 minutes or less.
- **When `DisruptionChanged` is published** (Simão's review on PR #83, 2026-11-26):
  1. The event shape stays as it is (amended at spec review on 2026-11-29: optional `starts_at` and
     `ends_at` are added). 005 publishes `DisruptionChanged` only for changes a passenger
     should see: creation, an operator edit or extension, closing and dismissal. An automatic
     disruption is not republished when only its delay minutes change; live tracking (004) shows the
     current delay. `delay_minutes` is therefore the delay when the event was published, not the
     current one.
  2. `closed` and `dismissed` are published and passenger-visible ("no longer applies"). A delay
     that keeps crossing the 5-minute threshold could open and close a disruption repeatedly; 005
     handles that, not 008.
  3. Trip scope ids are the planned trip id, the id a passenger subscribes to and
     `GET /api/v1/trips/{id}` uses, so 008 matches exactly.

## Inputs this feature consumes

| Input | Source | Status |
| --- | --- | --- |
| Lines, stops, variants, shapes, planned trips, stop times, active timetable, stable identifiers, snapshot load | 001 on `main`: [spec](../001-network-and-schedules/spec.md), [identifiers](../001-network-and-schedules/contracts/identifiers.md), [HTTP API](../001-network-and-schedules/contracts/http-api.md) | Merged (001 Built) |
| Arrival time next to departure at every stop time, with its ordering checks (NET-029 to NET-042) | 001b, `specs/001b-arrival-departure/` | PR #89, open |
| Per dated trip: `trip_activated`, `delay_changed` and `trip_ended` with its reason, committed with their cause; one cursor per dated trip | 004 [delay feed](https://github.com/Lufas360/MetroIsJustABus/blob/004-live-tracking-delays/specs/004-live-tracking-delays/contracts/delay-feed.md), LIV-014, LIV-019 | PR #65 (spec and contracts) and PR #66 (code), open; team plan: 005 starts after 004 Built (implementation starts before 004 Built: plan.md Complexity Tracking) |
| `DisruptionChanged` (scopes line, stop, trip; kind; status active, closed, dismissed; source telemetry or operator; `delay_minutes`; description) and the transactional outbox | `crates/contracts/src/core_events.rs`, `services/core-api/src/outbox.rs` | On `main`; publication rules from the owner's PR #83 answer; this feature adds optional `starts_at` and `ends_at` (version 1) |
| How 008 matches the event to subscriptions | 008 [events contract](https://github.com/Lufas360/MetroIsJustABus/blob/008-notifications-inbox/specs/008-notifications-inbox/contracts/events.md), proposed D-20 | PR #83, open; D-20 agreed as "active, closed and dismissed" |
| Access rules: `GET /api/v1/disruptions` P; `GET`, `POST /api/v1/admin/disruptions`, `POST /api/v1/admin/lines`, `POST /api/v1/admin/schedules` Op | [002 access matrix](../002-auth-roles-devices/contracts/access-matrix.md) | Merged; routes this feature adds need their own rows |
| Audit entry in the same transaction as each staff change | 013 (`services/core-api/src/audit.rs`, AUD-001 to AUD-005) | Merged (PR #68) |

If PR #65, #83 or #89 changes before approval, this spec follows the merged version and records the
difference.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A late trip becomes a disruption on its own (Priority: P1)

When a bus runs more than 5 minutes late, the system opens a disruption for that trip without anyone
acting, so passengers are told through the disruption list and their notifications (008). When the
trip recovers, the disruption closes and passengers are told it no longer applies.

**Why this priority**: FR-14 and D-07 are the core of this feature and the input for 008's
disruption notifications (FR-34). It needs only 004's delay feed and the event contract.

**Independent Test**: Drive a dated trip's delay through 240, 301, 420, 300 seconds with redelivered
copies, then end the trip, and check the disruptions stored and the events published.

**Acceptance Scenarios**:

1. **Given** an active dated trip with a delay of 240 seconds, **When** its delay changes to 301
   seconds, **Then** one automatic disruption of kind delay opens with source telemetry, scope the
   trip's planned trip id, and one `DisruptionChanged` with status active is published.
2. **Given** a dated trip whose delay is exactly 300 seconds, **When** the change is processed,
   **Then** no disruption opens (the rule is "more than 5 minutes").
3. **Given** an open automatic disruption, **When** the trip's delay changes from 360 to 420
   seconds, **Then** the disruption stays open, its stored current delay is updated, and no event is
   published.
4. **Given** an open automatic disruption, **When** the trip's delay returns to 300 seconds or less
   and stays there for the hold time (DIS-004, 5 minutes), **Then** the disruption closes and one
   `DisruptionChanged` with status closed is published.
5. **Given** an open automatic disruption, **When** the trip reaches its last stop (004 `trip_ended`
   with `last_stop`), **Then** the disruption closes and one closed event is published.
6. **Given** a delay change that has already been processed, **When** it is read again (restart,
   redelivery or a concurrent reader), **Then** no second disruption and no second event exist.
7. **Given** 005 has been behind, **When** it catches up on a trip whose entries open and close a
   disruption within the entries it reads together, **Then** it publishes only the net change, so
   passengers are not told about a delay that has already ended.
8. **Given** a trip with an unknown delay (no stop event yet), **When** it becomes active, **Then**
   no disruption opens.
9. **Given** a trip running early (negative delay), **When** it is processed, **Then** no disruption
   opens.
10. **Given** an open automatic disruption whose delay returned to 300 seconds or less, **When** the
    delay exceeds 300 seconds again within the hold time, **Then** the pending close is cancelled,
    the disruption stays open, and no event is published.
11. **Given** an open automatic disruption, **When** the trip ends by silence or by its vehicle
    moving on and becomes active again within the hold time, still above 300 seconds, **Then**
    nothing is published; if it does not become active again within the hold time, the disruption
    closes and one closed event is published.

---

### User Story 2 - Passengers see what is disrupted (Priority: P1)

A passenger sees the current and upcoming disruptions, automatic or created by staff, for the lines,
stops and trips they look at: what kind it is (delay, cancellation, diversion, other), what it
affects, when it applies and a description.

**Why this priority**: FR-02 requires delays, cancellations and diversions to be reflected in what
passengers see. 009 shows them next to schedules and the live map; without this list passengers
only learn of disruptions through notifications.

**Independent Test**: Create one automatic and three operator disruptions (one current, one
upcoming, one closed), then read the passenger list with and without a line, stop or trip filter.

**Acceptance Scenarios**:

1. **Given** active and closed disruptions, **When** a passenger (signed in or not) reads the
   disruption list, **Then** the active ones and those starting later appear, and closed or
   dismissed ones do not.
2. **Given** a diversion on line U1, a cancellation of a U1 trip calling at stop P, a closure of
   stop P and a delay on line S1, **When** the list is filtered by stop P, **Then** the first three
   appear once each and the S1 delay does not; filtered by line U1, the same three appear; filtered
   by the cancelled trip, the U1 diversion, the cancellation and the closure of P appear.
3. **Given** a disruption that matches a filter in more than one way, **When** the list is read,
   **Then** it appears once.
4. **Given** an automatic disruption, **When** a passenger reads it, **Then** it carries kind delay,
   source telemetry, its period and its trip scope, enough for 009 to word it, does not present the
   stored delay as the current one, and any generated description is in English.
5. **Given** an operator description containing markup or script, **When** it is returned, **Then**
   it is returned as plain text, never interpreted.
6. **Given** the disruption data cannot be reached, **When** a passenger reads the list, **Then**
   the answer is "temporarily unavailable", never an empty list presented as "no disruptions", and
   line, stop and schedule browsing keeps working (NFR-10).
7. **Given** automatic disruption processing is behind or stopped (DIS-027), **When** a passenger
   reads the list, **Then** the answer says that automatic disruptions may be out of date, and still
   lists the disruptions it has; when processing catches up, the notice disappears. With no buses
   reporting and nothing left to process, no notice is shown.
8. **Given** an automatic disruption that has not been published yet (its delay returned under 5
   minutes in the same read that opened it), **When** a passenger reads the list, **Then** it is not
   listed; staff see it in their list.

---

### User Story 3 - Staff create, edit, extend, close and dismiss disruptions (Priority: P2)

An operator records a disruption the buses cannot report (a cancelled trip, a diversion, a closed
stop for an afternoon), corrects or extends it, and ends it. The operator also reviews automatic
disruptions and can edit, extend or dismiss them; whatever the operator decides stands over
telemetry.

**Why this priority**: FR-37 and the operator half of FR-14. It builds on Story 1's storage and
events; automatic disruptions are useful without it, so it is P2.

**Independent Test**: As an operator, create, edit, extend and close an operator disruption; edit an
automatic one and then push the trip's delay back under 5 minutes; dismiss another automatic one;
close a third and push its trip over 5 minutes again; and check the stored state, the events, the
audit entries and the refusals for passengers.

**Acceptance Scenarios**:

1. **Given** an operator, **When** they create a disruption with kind cancellation, scope a planned
   trip, a period for today and a description, **Then** it is stored with source operator, an audit
   entry is written in the same step, and one active event is published.
2. **Given** an operator disruption, **When** the operator changes its description, scopes, kind or
   period, **Then** the change is stored, audited, and one active event with the new values is
   published.
3. **Given** an operator saves a disruption with no change to any value, **When** it is processed,
   **Then** nothing is stored, audited or published.
4. **Given** an open automatic disruption, **When** an operator edits or extends it, **Then** it
   becomes operator-controlled, its source becomes operator, one event is published, and later delay
   changes of that trip no longer change or close it, nor open a new automatic disruption while it
   is active (DIS-003).
5. **Given** an operator-controlled former automatic disruption, **When** the trip's delay returns
   to 300 seconds or less, **Then** it stays active until the operator closes it or its period ends.
6. **Given** an open automatic disruption, **When** an operator dismisses it, **Then** its status is
   dismissed, one dismissed event is published (none if it had never been published, DIS-007), and
   no new automatic disruption opens for that dated
   trip afterwards.
7. **Given** a closed automatic disruption, **When** an operator extends it, **Then** it becomes
   active again as operator-controlled and one active event is published. A dismissed disruption
   cannot be extended, edited or reactivated: the request is refused, nothing is stored, audited or
   published, and the operator can create a new disruption instead. If a newer automatic disruption
   is open for the same dated trip, reactivating the closed one is refused with a conflict that
   names the newer one, and nothing changes.
8. **Given** a disruption whose period end has passed, **When** the end time is reached, **Then** it
   closes and one closed event is published.
9. **Given** an operator, **When** they list disruptions for staff, **Then** they see active,
   upcoming, closed and dismissed ones, automatic and operator, with their source and change history
   (FR-37 "view automatically created ones").
10. **Given** a passenger, a device or no account, **When** they call any staff disruption route,
    **Then** the answer is unauthenticated or forbidden as the 002 access matrix defines, and
    nothing changes.
11. **Given** two operators edit the same disruption from the same version, **When** both save,
    **Then** exactly one edit is applied and the other is refused as based on an outdated version.
12. **Given** a create request repeated after a timeout, **When** both copies arrive, **Then** only
    one disruption, one audit entry and one event exist.
13. **Given** an automatic disruption that an operator closed, and the trip's delay then returns to
    300 seconds or less, **When** the delay exceeds 300 seconds again on the same dated trip,
    **Then** a new automatic disruption opens with a new id and source telemetry, one active event
    is published, and the closed one stays closed.
14. **Given** an active operator disruption of kind cancellation or delay whose scope includes a
    planned trip and whose period has started, **When** that trip's delay crosses 300 seconds,
    **Then** no automatic disruption opens and nothing is published.
15. **Given** an active operator disruption of kind diversion or other on a planned trip, or any
    operator disruption only on its line or a stop, **When** the trip's delay crosses 300 seconds,
    **Then** an automatic delay disruption opens as usual.
16. **Given** an open automatic disruption on a dated trip, **When** an operator creates a
    cancellation of that planned trip whose period has started, or such a cancellation's period
    starts, **Then** the automatic disruption closes at once and one closed event is published for
    it if it had been published (DIS-007) (the cancellation's own active event is published once, at
    its creation, DIS-015), and later crossings open nothing while the cancellation covers the trip.

---

### User Story 4 - Staff maintain the network (Priority: P3)

An operator creates, edits and retires lines, stops, route variants with their shapes, planned trips
and their stop times, so the network shown to passengers and used by buses and delays can change
without a new data snapshot.

**Why this priority**: FR-36, included by the owner. Passenger browsing, live tracking and automatic
disruptions all work on the loaded snapshot without it, so it comes last.

**Independent Test**: As an operator, add a stop to a variant with a valid shape and times, change a
trip's times, retire a trip, submit an edit that breaks the 001 validation rules, then read the
consultation answers, the audit log and the stored stop events of that trip, unchanged.

**Acceptance Scenarios**:

1. **Given** an operator, **When** they create a stop with a name and coordinate inside the network
   area, **Then** it is stored with a new stable identifier, audited, and listed to passengers.
2. **Given** a planned trip, **When** an operator replaces its stop times with valid ones, **Then**
   the old times are overwritten (no version is kept, FR-44), the before and after values are in the
   audit entry, and consultation shows the new times.
3. **Given** stored stop events and delays of that trip (004), **When** its times are edited,
   **Then** the stored scheduled times and delays are unchanged (FR-44), and only stop events
   processed afterwards compare with the new times. The comparison is 004's behaviour and is covered
   by 004's test `a_schedule_edit_never_changes_stored_events`
   (`services/core-api/tests/live/delay.rs` on #66); 005's tests check only that the edit leaves
   stored events unchanged.
4. **Given** an edit that would break a 001 validation rule (for example a stop far from the variant
   shape, times going backwards along a trip, or an arrival after its departure), **When** it is
   submitted, **Then** it is refused with every problem stated and nothing changes.
5. **Given** an operator retires a planned trip, **When** passengers consult the line, **Then** the
   trip is not shown, it stays stored with its identifier (NET-021), and history and subscriptions
   that name it keep resolving.
6. **Given** a stop used by in-service variants, **When** an operator retires it, **Then** the
   request is refused and lists the variants that use it.
7. **Given** two operators edit the same item from the same version, **When** both save, **Then**
   one edit is applied and the other is refused as outdated.
8. **Given** an edit is being saved, **When** a passenger consults the network at the same time,
   **Then** they see either the whole edit or none of it.
9. **Given** an operator, **When** they create a new line with a variant whose stops and shape pass
   the 001 checks, **Then** it is accepted although NET-001 lists only five lines, audited, and
   shown to passengers; retiring one of the five real lines with no in-service variants is also
   accepted.
10. **Given** staff edits exist, **When** a new network snapshot is loaded, **Then** the items the
    snapshot contains take the snapshot's values, staff edits to them included, and items created by
    staff stay in service (NED-009).

---

### Edge Cases

- **Delay that keeps crossing the threshold**: 301, 290, 305, 280 seconds on consecutive stops.
  Passengers must not receive an open and close pair at every stop: the 290 starts the hold, the
  305 cancels it, and nothing is published until the delay stays at 5 minutes or less for the hold
  time (DIS-004).
- **Trip ended by silence or by its vehicle moving on**: 004 logs `trip_ended` with `silence` (30
  minutes without telemetry) or `vehicle_moved_on`, and may log `trip_activated` again later (bus
  back online, replacement bus, recovery after a core outage). An automatic disruption treats these
  like a return under the threshold, so the same hold (DIS-004) avoids a closed and active pair when
  the trip comes back still late within the hold time. After the hold has closed it, the ended
  trip's delay counts as unknown, so coming back above 5 minutes is a crossing and reopens the same
  disruption, unless an operator dismissed it or an operator cancellation or delay covers the trip
  (DIS-003, DIS-010, DIS-026).
- **Reactivation still late**: after an automatic close (hold completed), the same dated trip
  exceeding 5 minutes again reopens the same automatic disruption (same id), so a passenger sees one
  disruption per trip and day, not a series. The reopen starts a new period at the reopen time; the
  earlier period stays in the history.
- **Operator close, then a new delay**: after an operator closes an automatic disruption, a later
  crossing on the same dated trip opens a new automatic disruption (DIS-003; Story 3, scenario 13).
- **Operator cancellation or delay already on the trip**: a crossing during it opens nothing
  (DIS-026). An automatic disruption that is open when the operator disruption becomes active, at
  creation or when its period starts, closes at once without a hold and the operator's disruption
  replaces it (DIS-028). An operator disruption whose period has not started yet, or has ended, does
  not stop a crossing from opening one (confirmed by the owner).
- **Takeover, then a new delay**: while an automatic disruption that an operator edited or extended
  is active, crossings on that dated trip open nothing; the trip keeps one active disruption, the
  operator's. Once it is closed, a later crossing can open a new automatic disruption (DIS-003).
- **One planned trip, several service dates**: the trip scope is the planned trip id (owner answer
  3), so the event does not say which date. The stored disruption keeps its dated trip and its
  period, which the passenger list shows. Automatic disruptions of the same planned trip on
  different dates are separate disruptions.
- **Building the trip scope**: the planned trip id of a dated trip is taken from stored trip data,
  not by splitting the dated trip id, because 001 forbids parsing identifiers except to build a
  dated trip id.
- **Delay feed for a trip unknown to the timetable**: 004 logs nothing for unmatched events, so no
  disruption can open for them.
- **Operator dismisses, then the delay grows**: no automatic disruption reopens for that dated trip
  (Story 3, scenario 6); the operator can create one.
- **Operator edit and telemetry close at the same moment**: changes to one disruption are applied
  one at a time. If the telemetry close is applied first, the operator's edit is refused as outdated
  and the operator sees the closed disruption, which they can extend (Story 3, scenario 7). If the
  operator's edit is applied first, the telemetry close is not applied to it, nor is any later delay
  change, and no new automatic disruption opens while it is active (DIS-003).
- **Upcoming disruption**: an operator disruption whose period starts later is published at
  creation, so subscribers are told in advance. The event carries the period in `starts_at` and
  `ends_at` (DIS-016), so 008 can say when it applies; the passenger list shows the same period.
- **Disruption scope naming a retired item**: refused at creation or edit; an existing disruption
  whose item is retired later stays in history and still names it.
- **Ordering of events for one disruption**: events of the same disruption are published in the
  order of their changes; 008 consumes them in that order or tolerates redelivery as its contract
  states. A dismissed or closed event must never be followed by an older active one.
- **Automatic processing behind or stopped**: a bug, a blocked feed or a long catch-up after an
  outage leaves trips late without a disruption; passengers see the out-of-date notice and staff see
  the lag (DIS-027), while operator disruptions keep working.
- **Broker or notifications down**: disruption changes are stored with their outbox entry; events
  are published when the broker returns, none lost (NFR-09, NFR-13). Passengers still read the list.
- **Core restart mid-change**: a change and its cursor, outbox entry and audit entry commit together
  or not at all; on restart 005 resumes from the stored per-trip cursors.
- **Clock change or after midnight**: periods are instants in UTC and shown in Europe/Lisbon time
  (NFR-11); a dated trip after midnight belongs to its service date (NET-014).
- **Edit of a trip that is running**: allowed; 004 compares later stop events with the new times and
  stores the time it used (004 edge case "schedule changed while a trip runs").
- **Edit of the timetable that is not active**: allowed and validated the same way; passengers see
  it only when that timetable is active (NET-013).

## Requirements *(mandatory)*

### Functional Requirements

**Automatic disruptions (FR-14, D-07)**

- **DIS-001** (FR-14, D-07): The system MUST open an automatic disruption, kind delay and source
  telemetry, when an active dated trip's current delay exceeds 300 seconds, using 004's delay feed.
  An unknown delay, a negative delay or exactly 300 seconds MUST NOT open one.
- **DIS-002** (FR-14): An automatic disruption MUST close when its trip's delay returns to 300
  seconds or less, or when the trip ends, subject to the hold of DIS-004. Ending at the last stop
  (004 `last_stop`) MUST close it at once, as MUST its replacement by an operator disruption
  (DIS-028).
- **DIS-003** (FR-14, spec review 2026-11-29): There MUST be at most one open automatic disruption
  per dated trip. A crossing is a delay change that takes the trip's current delay from 300 seconds
  or less, or unknown, to more than 300 seconds. A trip that ended by silence or by its vehicle
  moving on counts as having an unknown delay, so its reactivation above 300 seconds is a crossing
  (owner decision 2026-11-29); a trip ended at its last stop keeps its last delay. After an
  automatic close, a later crossing MUST reopen that disruption (same id). After an operator close,
  a later crossing MUST open a new automatic disruption. While an automatic disruption that an
  operator took over (edited or extended) is active, a crossing MUST NOT open a new one; once it is
  closed, a later crossing MUST open a new automatic disruption. After an operator dismissal, no
  automatic disruption opens (DIS-010). DIS-026 adds the case of an operator cancellation or delay
  on the trip.
- **DIS-004** (FR-14, owner answer 2 on PR #83, Clarifications 2026-11-28): A close caused by the
  delay returning to 300 seconds or less, or by the trip ending by silence or by its vehicle moving
  on, MUST start a hold. The disruption MUST stay open with nothing published during the hold. If
  the delay exceeds 300 seconds again, or the trip becomes active again above 300 seconds, within
  the hold, the pending close MUST be cancelled and nothing published. Otherwise the disruption MUST
  close when the hold ends and the closed event MUST be published then if it had been published
  (DIS-007). The hold MUST default to 5 minutes and MUST be configurable per environment.
  *Justification*: in the official timetable of the current snapshot
  (`services/core-api/data/network/snapshot.json`, official trips only: 979 trips, 14,483 intervals
  between consecutive stops), the median interval is 82 seconds and 99% are at most 296 seconds (the
  longest is 392). With a 5-minute hold, the delay at the next stop is therefore almost always known
  before the close is published, so a one-stop dip under the threshold does not reach passengers.
  These are scheduled intervals; a late bus can take longer between stops, which is why the value is
  configurable.
- **DIS-005** (FR-14, FR-34, Clarifications 2026-11-28): An automatic disruption's scope MUST be
  only the planned trip id of its dated trip; its line and stops MUST NOT be added. Passengers
  subscribed to the trip are notified (008); line-wide problems are operator disruptions.
- **DIS-006** (FR-14, NFR-03): The system MUST read 004's feed with one cursor per dated trip, and
  MUST store each cursor in the same all-or-nothing step as the disruption change and outbox entry
  it causes, so a restart, redelivery or concurrent reader produces no duplicate disruption or
  event.
- **DIS-007** (NFR-03, NFR-13): When several entries of the same trip are read together (catch-up
  after an outage), the system MUST publish only the net change between the last published state and
  the state after those entries. An automatic disruption that closes or is dismissed before it was
  ever published, including a delay that crosses and returns within one read, MUST NOT publish any
  event; its opening
  and closing stay in its history (analysis 2026-11-29).

**Operator disruptions and precedence (FR-14, FR-37)**

- **DIS-008** (FR-37): Staff MUST be able to create disruptions with: one or more scopes (line,
  stop, planned trip); a kind (delay, cancellation, diversion, other); a period with a start and an
  optional end; and a description. Every scope MUST name an existing item in service; the end, when
  given, MUST be after the start; the description MUST be non-empty and of bounded length set in the
  plan.
- **DIS-009** (FR-37, Clarifications 2026-11-29): Staff MUST be able to edit any value of a
  disruption, extend it (move or remove its end, or make a closed one active again), close it and
  dismiss it. A dismissal MUST be final: any edit, extension, close or reactivation of a dismissed
  disruption MUST be refused and change nothing, and the dated trip stays blocked for automatic
  disruptions (DIS-010). Reactivating a closed automatic disruption MUST be refused, naming the
  newer one, while a newer automatic disruption is open for the same dated trip.
- **DIS-010** (FR-14, spec review 2026-11-29): An operator edit, extension, close or dismissal of an
  automatic disruption MUST make it operator-controlled, with source operator, and MUST cancel any
  pending close of its hold, so an edit or extension publishes the disruption as active. Telemetry
  MUST NOT change, close or reopen an operator-controlled disruption. An operator dismissal MUST
  stop new automatic disruptions for that dated trip for good. A takeover MUST stop them only while
  the operator-controlled disruption is active, and an operator close MUST NOT stop them (DIS-003).
- **DIS-026** (FR-14, Clarifications 2026-11-29): A crossing MUST NOT open or reopen an automatic
  disruption while an active operator disruption of kind cancellation or delay has the trip's
  planned trip id in its scope and its period covers the time of the crossing. An operator
  disruption of kind diversion or other on the trip, or one whose scope names only the trip's line
  or stops, MUST NOT prevent it, and neither does one whose period has not started or has ended.
- **DIS-028** (FR-14, decision 2026-11-29): When an operator disruption of kind cancellation or
  delay with the trip's planned trip id in its scope becomes active (created with its period
  started, or its period start is reached) while that dated trip has an open automatic disruption
  that no operator has taken over (including one whose trip has ended and is in its hold), the
  automatic disruption MUST close at once, without the hold of DIS-004, in the same all-or-nothing
  step, and one closed event MUST be published for it if it had been published (DIS-007). Its
  history MUST name the operator disruption as the cause. After the operator disruption no longer
  covers the trip, a later crossing MUST open a new automatic disruption, as after an operator close
  (DIS-003).
- **DIS-011** (FR-14, NFR-03): Changes to the same disruption MUST be applied one at a time. A staff
  change based on an outdated version, including one made outdated by a telemetry change, MUST be
  refused. A version is outdated only when a field staff can edit or the status changed since (open,
  close, reopen, replacement); a telemetry change of only the stored delay or of the pending hold
  does not make it outdated (analysis 2026-11-29). Once a staff change is applied, no telemetry
  change processed afterwards MUST alter that disruption, whatever time its cause was recorded.
- **DIS-012** (FR-37, NFR-11): A disruption whose period end is reached MUST close at that time.
- **DIS-013** (NFR-03): A repeated staff create or change request (retry after a timeout) MUST NOT
  produce a second disruption, audit entry or event.
- **DIS-014** (FR-41): Every staff change to a disruption MUST write an audit entry with the values
  before and after, in the same all-or-nothing step as the change (013, AUD-003). Telemetry changes
  are not staff changes and are recorded only in the disruption's history.

**Publication (FR-34, NFR-09, owner answers on PR #83)**

- **DIS-015** (NFR-02, NFR-09, spec review 2026-11-29): The system MUST publish `DisruptionChanged`,
  extended with the optional `starts_at` and `ends_at` of DIS-016 and still at version 1 (an
  additive change), through the transactional outbox for, and only for: creation (automatic open or
  reopen, or operator create), an operator edit or extension, closing and dismissal. A change of
  only the delay minutes of an open automatic disruption MUST NOT publish an event, and a staff save
  that changes nothing MUST NOT either.
- **DIS-016** (FR-34, spec review 2026-11-29): `delay_minutes` MUST be the delay when the event is
  published, for disruptions with `origin = automatic`, taken over or not, and the event MUST carry
  status active, closed or dismissed as stored after the change. `starts_at` and `ends_at` MUST be
  the disruption's period after the change, as UTC instants; `ends_at` is absent while the period
  has no end. For an automatic disruption, `starts_at` is when it opened or was last reopened and
  `ends_at` is set when it closes. A reopen sets `starts_at` to the reopen time and clears
  `ends_at`; the earlier period stays in the disruption's history.
- **DIS-017** (FR-34): Trip scope ids in events and in the passenger list MUST be planned trip ids,
  matched exactly by 008.
- **DIS-018** (NFR-09): Events of one disruption MUST be published in the order of its changes.

**Passenger and staff views (FR-02, FR-37, FR-43, FR-45)**

- **DIS-019** (FR-02, Clarifications 2026-11-29): Passengers, with or without an account, MUST be
  able to list active and upcoming disruptions, filtered by line, stop or planned trip, with kind,
  scopes, period, source, status and description. Closed and dismissed disruptions MUST NOT appear
  in that list, and neither MUST an automatic disruption that has never been published (DIS-007);
  staff still see it (DIS-021). A filter MUST include related scopes, using the in-service network
  at the time of the request: a stop includes the lines with an in-service variant through it and
  the in-service planned trips calling at it; a line includes its stops and its planned trips; a
  planned trip includes its line and the stops it calls at. Each disruption MUST appear at most
  once. This widening applies only to the passenger list; event scopes and 008's matching stay exact
  (DIS-017).
- **DIS-020** (FR-02, owner answer 1, decision 2026-11-29): The passenger list MUST expose an
  automatic disruption through structured fields (kind delay, source telemetry, period and trip
  scope), from which the passenger web (009) words it, for example as a delay of more than 5 minutes
  with a link to live tracking. The list MUST NOT present the stored delay as the current one. Any
  description the backend generates MUST be in English, like the API's other messages.
- **DIS-021** (FR-37, FR-46): Staff MUST be able to list all disruptions, including closed,
  dismissed and automatic ones, filtered by status, source, scope and time, and to see each one's
  history of changes with who or what caused each.
- **DIS-022** (FR-43): Passenger reading MUST stay public (P) and every staff route MUST be operator
  or admin (Op), as the 002 access matrix lists; any route this feature adds MUST get its own matrix
  row reviewed before the Plan gate.
- **DIS-023** (FR-45): Disruptions and their history MUST be kept permanently.
- **DIS-024** (NFR-10, NFR-03): Disruption reading or processing failure MUST NOT make line, stop
  and schedule browsing unavailable; when disruption data cannot be reached the answer MUST be
  "temporarily unavailable", not an empty list.
- **DIS-025** (security): Descriptions MUST be stored and returned as plain text and never
  interpreted as markup by any producer in this feature.
- **DIS-027** (NFR-03, NFR-10, Clarifications 2026-11-29): Automatic disruption processing MUST
  count as behind or stopped when a committed 004 feed entry has stayed unprocessed for longer than
  a threshold, or when processing has not completed a pass within that threshold; the threshold is
  configurable and set in the plan. Having nothing to process, for example with no buses reporting,
  MUST NOT count as behind. While behind or stopped: the passenger list MUST say that automatic
  disruptions may be out of date; the staff list MUST show when the last feed entry was processed
  and how old the oldest unprocessed entry is; and each processing failure MUST be logged with its
  reason. Readiness (`/readyz`) MUST NOT depend on it, so browsing and the rest of `core-api` stay
  available (NFR-10).

**Network editing (FR-36, FR-44)**

- **NED-001** (FR-36): Staff MUST be able to create, edit and retire lines, stops, route variants
  (ordered stops and shape), timetables (a line's table for one day type, official or derived),
  planned trips and their stop times (departure and arrival, 001b), in any stored timetable.
- **NED-002** (FR-36, NET-021): "Delete" MUST retire the item: it is marked out of service, hidden
  from passengers and kept with its identifier, so history, tickets, subscriptions and disruptions
  that name it keep resolving.
- **NED-003** (FR-36, NET-004, NET-032, Clarifications 2026-11-29): Every edit MUST pass the 001 and
  001b validation rules for the data it touches before it is applied; an edit that fails MUST be
  refused with every problem stated and MUST change nothing. NET-001 (exactly the five real lines
  and nothing the sources do not support) and NET-004's "all five lines are present" apply only to
  the snapshot load, not to staff edits: staff MAY create lines and stations and MAY retire any line
  or station, including the five real lines, subject to NED-004.
- **NED-004** (FR-36): Retiring an item still used by in-service items (a stop by a variant, a
  variant by a trip, a line by a variant, a timetable by a trip) MUST be refused and list those
  items.
- **NED-005** (FR-44): Edits MUST overwrite the stored values (no versions). Stop events and delays
  already stored MUST keep the scheduled time they were compared with.
- **NED-006** (FR-41): Every applied edit MUST write an audit entry with the values before and after
  in the same all-or-nothing step; a refused edit MUST leave no entry.
- **NED-007** (NET-021, NET-022): Items created by staff MUST get stable identifiers that follow the
  001 identifier rules and are never reused. The 001 consultation contract MUST stay compatible: any
  change to it MUST be additive.
- **NED-008** (NFR-03, NET-025): Each edit MUST be all-or-nothing; readers MUST never see part of an
  edit. An edit based on an outdated version MUST be refused, and a repeated request MUST NOT apply
  twice.
- **NED-009** (FR-36, FR-01.5, NET-025, Clarifications 2026-11-28): Loading a new snapshot MUST
  replace the values of the items it contains, including items staff edited, and MUST NOT retire
  items created by staff because they are absent from the snapshot. Each staff change it overwrites
  stays in the audit log. Loading the same snapshot again changes nothing (001 load rule), so a
  redeploy does not undo edits.
- **NED-010** (FR-01.5, NET-007): The source record MUST state that staff edits may have changed the
  loaded data after the snapshot, and point to the audit log as the record of each change.

### Key Entities

- **Disruption**: id; kind; status (active, closed, dismissed); source (telemetry or operator, with
  whether an operator has taken over an automatic one); scopes (line, stop, planned trip ids);
  period (start, optional end, UTC); description; for automatic ones, the dated trip and the stored
  delay; version for concurrent edits; when created and last changed. Kept permanently.
- **Disruption change**: disruption, what changed (values before and after), cause (operator
  account, delay feed entry, hold end, period start, period end, or the operator disruption that
  replaced it), whether an event was published, when. Kept permanently.
- **Delay feed cursor**: per dated trip, the last 004 feed entry processed, stored with the change
  it caused.
- **Automatic processing status**: when the last feed entry was processed, the age of the oldest
  unprocessed entry, and whether processing counts as behind or stopped (DIS-027).
- **Network item edit**: the 001 line, stop, variant, planned trip or stop time changed, with the
  audit entry (013) that records who, what, when, before and after.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Threshold tests at 299, 300, 301 seconds and back produce 0 incorrect opens or closes,
  including unknown and negative delays.
- **SC-002**: An automatic disruption appears in the passenger list within 10 seconds of the stop
  event that caused it being stored. This is an illustrative target set by analogy with D-18 (the
  10-second position freshness of NFR-12), not a stakeholder figure. The feature's end-to-end run
  measures it, or the evidence records it as not measured.
- **SC-003**: In precedence tests (edit, extend, close, dismiss, each against later and concurrent
  telemetry changes), telemetry changes an operator-controlled disruption in 0 cases.
- **SC-004**: Under redelivery, concurrent readers, duplicate staff requests and a crash between
  storing and acknowledging, each change produces exactly one stored disruption change, one audit
  entry where audited, and at most one event: exactly one when DIS-015 publishes it, none under
  DIS-007.
- **SC-005**: In a run where a trip's delay changes 20 times while above 5 minutes, 0 events are
  published for those changes; every published event is one of creation, operator edit or extension,
  close or dismissal.
- **SC-006**: 100% of staff disruption and network routes refuse passengers, devices and anonymous
  callers, and 100% of refused calls change nothing.
- **SC-007**: 100% of invalid network edits in the failure tests are refused with no stored change
  and no audit entry; 100% of applied edits have one audit entry with values before and after.
- **SC-008**: After a schedule edit, 100% of previously stored stop events and delays keep their
  scheduled time and delay.
- **SC-009**: With the broker or notifications stopped, disruptions are still created and listed;
  after recovery, 0 events are lost (NFR-10, NFR-13).
- **SC-010**: Hold tests (a dip under 5 minutes for one stop, a return still late within the hold
  after silence or a replacement bus, a dip that lasts longer than the hold, the hold at exactly its
  configured length, the last stop during a hold) publish 0 close events for cancelled holds and
  exactly one for each completed hold of a published disruption (none for one never published,
  DIS-007).
- **SC-011**: With automatic disruption processing stopped and then held back, 100% of passenger
  list reads after the threshold carry the out-of-date notice, 0 reads carry it with nothing to
  process, and readiness stays ready throughout.

## Assumptions

- ASM-01: 004's delay feed (PR #65) is the input contract: per-trip cursors, entries only on real
  changes, `trip_ended` with `last_stop`, `vehicle_moved_on` or `silence`, and possible ended and
  activated pairs after an outage or with a replacement bus. The plan follows the merged version.
- ASM-02: 005 runs inside `core-api`, next to 004, sharing its database; the delay feed is not a
  network interface.
- ASM-03: The open and close rule is the owner's (004 ASM-12). The 5-minute threshold is D-07 and is
  not configurable in this feature; the 5-minute hold (DIS-004) is a separate value and is
  configurable.
- ASM-04: "Operator changes take precedence" means an operator-touched automatic disruption leaves
  telemetry control for good, and only an operator dismissal stops new automatic disruptions for
  that dated trip. Confirmed by Simão (owner) at spec review on 2026-11-29.
- ASM-05: "Extend" covers moving or removing a disruption's end and making a closed one active
  again; adding scopes is an edit. A dismissed one cannot be extended (DIS-009).
- ASM-06: An upcoming operator disruption is published at creation, with its period in the optional
  `starts_at` and `ends_at` (DIS-016). The fields are additive, so the event stays at version 1 and
  a consumer that ignores them keeps working. 008 (Ivo) is told in the 005 pull request; using the
  period in notification text is 008's choice.
- ASM-07: The passenger-facing wording of automatic disruptions belongs to the passenger web (009),
  built from the structured fields (kind, source, period, scope). Any description the backend
  generates is in English, like the API's other messages. Decided by Simão (owner) on 2026-11-29; to
  confirm with André (009) in the PR review.
- ASM-08: FR-02 is met by the disruption list and the events; 001's consultation answers do not
  change. 009 combines them with schedules and live tracking. The plan may propose an additive field
  if 009 asks for one. To confirm with André (009) in the PR review.
- ASM-09: "Delete" in FR-36 is read as retiring (NED-002), because NET-021 and FR-45 keep
  identifiers and history; physical deletion is out of scope.
- ASM-10: Editing a timetable does not regenerate the derived timetable from the official one; each
  is edited on its own.
- ASM-11: The admin pages are 010 (Luís) and the passenger pages 009 (André); 005 delivers the
  behaviour and the HTTP interface they use.
- ASM-12: Staff are operators or admins (002); admin may do everything an operator may. No finer
  permission is added.
- ASM-13: The hold measures time on the core clock from the feed entry that started it. A trip ended
  by silence already had 30 minutes without telemetry (004 LIV-019 c) before the hold starts.
