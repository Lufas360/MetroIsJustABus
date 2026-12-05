# Feature Specification: Staff disruption console

**Feature Branch**: `010a-admin-disruptions` (proposed implementation branch)  
**Created**: 2026-12-05  
**Status**: Owner-authorized implementation on 2026-12-05. Independent implementation PR review pending.  
**Input**: Give operators and administrators a disruption list, detail and lifecycle controls using merged 005.

## Owner Scope Approval

**Approver**: Luís Henriques (010 owner) | **Date**: 2026-12-05 | **Source**: owner approval relayed from the Orca coordinator chat.

> disruptions: operators and admins can list, create, edit, close, and dismiss disruptions using the merged API — Approve

The 010 owner then directed implementation to start, with teammate review on the implementation PRs. [Plan decision brief](plan-review.md).

## User Scenarios & Testing

### User Story 1 - Review disruptions (Priority: P1)

**Why this priority**: Find manual and automatic records and understand their status and history.  
**Independent test**: Open a staff list seeded with both origins and multiple statuses, filter, page and open detail.

1. **Given** an operator or admin with mixed records, **when** they filter by origin/status/scope and page, **then** matching items and their history are available, including automatic records never published to passengers.
2. **Given** lag or an unavailable datastore, **when** staff opens the list, **then** a lagged successful page is marked stale and a failed page shows explicit retry. The two states remain distinct.
3. **Given** an anonymous, expired, passenger or device caller, **when** they enter directly or call the API, **then** restricted content stays hidden and API authentication/permission responses are respected.

### User Story 2 - Create an operational notice (Priority: P2)

**Why this priority**: Publish a dated notice on an existing line, stop or planned trip.  
**Independent test**: Create an operator disruption with two scopes, then inspect staff detail and passenger visibility.

1. **Given** an allowed session and valid scopes and period, **when** the operator creates a notice, **then** the returned record opens with operator origin and the public API reflects it when 005 visibility rules apply.
2. **Given** a lost create response or double submission, **when** the same account retries the frozen intent, **then** the same record is returned and no audit/history/outbox change is duplicated.
3. **Given** a retired newly added scope, duplicate scope, inverted period or idempotency conflict, **when** creation is refused, **then** the form retains the draft and explains how to recover without silently creating another record.

### User Story 3 - Manage an existing disruption (Priority: P3)

**Why this priority**: Edit or extend a record, take over an automatic notice, close it or dismiss it permanently.  
**Independent test**: Use an automatic and a closed record plus two clients with the same version.

1. **Given** a staff edit on an automatic record, **when** values change, **then** detail shows operator takeover and retains automatic origin. Staff can close and explicitly reactivate a closed record and dismiss a record permanently.
2. **Given** a concurrent edit or worker update, **when** stale staff submits a different change, **then** current values appear alongside the draft. Any retry uses a freshly reviewed version.
3. **Given** a newer automatic record for the same dated trip or a final dismissal, **when** an unavailable transition is attempted, **then** the UI explains the conflict, links to the newer ID where supplied and keeps server state intact.
4. **Given** a lost edit, close or dismiss response, **when** the operator reconciles, **then** the latest detail and history determine whether any further action is needed. A repeated close/dismiss at the target status produces no second effect.

### Edge Cases

Site-time offsets must remain explicit during Lisbon DST changes. Staff descriptions and history are plain text. Effect of closing an automatic disruption before publication is decided by 005.

## Requirements

### Functional Requirements

- **F1**: Provide staff-only discovery and history, filters, cursor traversal and processing lag visibility.
- **F2**: Provide scoped, period-aware creation with one safe logical attempt and accurate validation feedback.
- **F3**: Support versioned edits, takeover, closure, explicit reopening and final dismissal, with conflict reconciliation.

Primary requirement: **FR-37**. Supporting traceability: FR-02 (passenger effects), FR-41 (producer audit), FR-43 (access), NFR-02/03/04/11 and PROC-01. See [project requirements](../../docs/requirements.md).

### Key Entities

Disruption, scope, effective period, processing status, history entry, logical create attempt.

## Success Criteria

- **SC-001**: Both staff roles complete browse and lifecycle flows through the normal SPA; the three denied credential classes and invalid sessions expose no staff data.
- **SC-002**: A dropped create response and duplicate submission produce one disruption and one applied audit/history effect for the created item.
- **SC-003**: Each conflict or outage scenario leaves a clear next action and no silent overwrite.

## Assumptions

The staff list is the entry point; linked detail opens by ID. Scope suggestion lists can be incomplete, so allow known planned IDs and rely on staff mutation validation.

## Clarifications

### 2026-12-05 — Source review

- Operator and admin sessions can use every staff route. Automatic origin is immutable and staff takeover changes the source, as implemented by #93.
- Period describes the same disruption as its scopes. Scope trip IDs are planned IDs. A dated ID identifies a particular automatic disruption's trip instance.
- Closed items may be reactivated explicitly. Dismissed items are final. The server decides public visibility and publication.

- The shared #59 shell provides an authenticated staff session to the disruption view. Focused reuse of the relevant #59 changes is the shared integration scope. Existing fleet, devices and session behavior remain part of the shell acceptance. [Assembly](handoff.md#shared-shell-assembly).

Sources and open points are in [research.md](research.md) and [contracts/backend.md](contracts/backend.md). These are findings from the base and proposed UI choices awaiting team review. The shell decision is a confirmed scope input. Independent review remains pending.
