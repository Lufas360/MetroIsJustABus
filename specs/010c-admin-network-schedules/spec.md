# Feature Specification: Staff network and schedule editing

**Feature Branch**: `010c-admin-network-schedules` (proposed implementation branch)  
**Created**: 2026-12-05  
**Status**: Owner authorized implementation on 2026-12-05. Independent implementation PR review pending  
**Input**: Let operators and administrators maintain lines, stops, variants, timetables and planned trips with complete staff search in the first release and merged 005 detail and editing.

## Owner Scope Approval

**Approver**: Luís Henriques (010 owner) | **Date**: 2026-12-05 | **Source**: owner approval relayed from the Orca coordinator chat.

> network and schedule editor: operators and admins manage lines, stops, variants, timetables, and trips, and complete staff search is required for the first release — Approve

The owner subsequently directed implementation to begin with teammate review on the implementation PRs. See [implementation handoff](handoff.md).

## User Scenarios & Testing

### User Story 1 - Search and inspect every network record (Priority: P1)

**Why this priority**: Staff must find records they need to maintain even when passengers cannot see them and staff do not know their identifiers.  
**Independent test**: Using both staff roles, find records of all five kinds by browsable context and search terms, follow multiple pages, and open their staff details.

1. **Given** lines, stops, variants, timetables and planned trips in storage, **when** staff search by a real name, line context or available schedule filters without an exact record ID, **then** the relevant records appear with enough context and service state to open the existing staff detail.
2. **Given** retired items of each kind, an empty timetable, an inactive-kind timetable/trip, a future timetable and trips omitted for the public service date, **when** staff browse all statuses or use applicable filters, **then** those records are discoverable and their retained detail opens without requiring their IDs in advance. The public listing remains unchanged.
3. **Given** multiple matching pages in fixed data, **when** staff follow the returned continuation, **then** every matching record appears once. Changing kind or filters or explicitly refreshing starts a new traversal, and a late response from an old query is ignored.
4. **Given** an invalid search, empty matches, an unavailable/unloaded network or a dropped page response, **when** staff search or retry, **then** each state is distinguishable and retry preserves the intended query. A detail that disappears in the meantime is handled without affecting the list.
5. **Given** a passenger, bus/validator device or a missing, invalid or expired session, **when** staff search or detail is requested directly, **then** authorization prevents access to staff data and the SPA clears restricted state on session loss.

### User Story 2 - Maintain lines, stops and variants (Priority: P2)

**Why this priority**: Update network records and shape safely.  
**Independent test**: Create a line and stops, edit them and create a valid staff variant, then exercise stale and invalid edits.

1. **Given** valid values, **when** staff creates or edits the line, stop or variant, **then** updated versions and geometry come from staff detail and passenger reads reflect in-service changes.
2. **Given** invalid geometry/relationships or a protected snapshot variant stop change, **when** submitted, **then** the validator feedback is visible and no partial change is presented as saved.
3. **Given** concurrent edits or a missing response, **when** the operator reconciles, **then** latest values, service state and the draft are available for deliberate retry and no competing update is silently overwritten.

### User Story 3 - Maintain and retire schedule and network records (Priority: P3)

**Why this priority**: Maintain timetable and trip times and retire items in dependency order.  
**Independent test**: Use a trip with nullable arrival and an after-midnight departure, then retire it and check dependent records.

1. **Given** compatible timetable and variant, **when** creating/editing timetable and trip times, **then** staff detail preserves elapsed seconds, day type and kind, and a matching public service date reflects the changes.
2. **Given** malformed/order-invalid times or a request that changes trip identity, **when** saving, **then** the UI keeps the draft and explains the server rejection.
3. **Given** an in-use record, **when** retirement is refused, **then** linked dependents can be inspected and resolved first. Repeated retirement of a retired record is harmless, and historical identity stays available by staff ID.
4. **Given** an interrupted multi-record replacement, **when** work resumes, **then** the UI reloads affected IDs and shows the steps that applied and what remains.

### Edge Cases

Do not write over retired records, reuse retired IDs or persist drafts containing internal data across sign-out. Partial replacement sequences are separate mutations and must be reconciled.

## Requirements

### Functional Requirements

- **F1**: Provide complete staff browsing and search across all five stored record kinds, independent of public service filters and without an ID prerequisite. Include retained retired records and support service-state filtering and paged results. Open 005 detail for current versions and editing.
- **F2**: Support typed creation and editing of each kind with versions, validator messages and safe recovery.
- **F3**: Support explicit retirement, dependency navigation and staged replacements with no implied cascade.

Primary requirement: **FR-36**. Supporting traceability: FR-01 (passenger visibility), FR-41/44 (producer audit/history), FR-43, NFR-02/03/04/11 and PROC-01. See [project requirements](../../docs/requirements.md).

### Key Entities

Line, stop, variant and geometry, timetable, planned trip, stop time, version and dependency.

## Success Criteria

- **SC-001**: Staff can create, edit, open and retire a disposable example of each of the five kinds using real 005 routes.
- **SC-002**: In a fixed multi-page fixture spanning the five kinds, search through the real staff API finds each expected record once, including all retained retired and otherwise unlisted fixture records, and opens their detail without prior IDs. Public reads continue to hide the appropriate records.
- **SC-003**: Concurrency, invalid input, lost responses and dependency failures are visible and leave zero duplicate or silently overwritten changes.

## Assumptions

The first release depends on the implemented [staff search producer slice](backend-dependency.md). Complete discovery is a release requirement. Direct ID lookup can remain a shortcut to staff detail.

## Clarifications

### 2026-12-05 — Source review

- 005 authorizes both operator and admin sessions. Delete is retirement with retained identity/history.
- The user requires complete staff search for the first release. Public 001 queries and 005 known-ID detail leave a confirmed discovery gap, so this release requires a separately reviewed producer API.
- Version and complete editable values are obtained from staff detail before edits. Schedule time inputs are service-day elapsed times, with nullable arrivals.

Sources and open points are in [research.md](research.md) and [contracts/backend.md](contracts/backend.md). Owner authorization and independent review status are recorded in the [implementation handoff](handoff.md).
