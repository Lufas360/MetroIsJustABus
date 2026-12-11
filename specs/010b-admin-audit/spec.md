# Feature Specification: Administrator audit page

**Feature Branch**: `010b-admin-audit` (proposed implementation branch)  
**Created**: 2026-12-05  
**Status**: Owner-approved scope on 2026-12-05. Awaiting named `review-spec`  
**Input**: Expose the merged audit read contract in a filterable, cursor-paged administrator page.

## Owner Scope Approval

**Approver**: Luís Henriques (010 owner) | **Date**: 2026-12-05 | **Source**: owner approval relayed from the Orca coordinator chat.

> audit log: admins get a read-only audit log with filters and pagination, operators have no access — Approve

This records the approval of business scope. Named `review-spec` and Plan/contract approvals are recorded separately. See [Plan decision brief](plan-review.md).

## User Scenarios & Testing

### User Story 1 - Inspect the audit trail (Priority: P1)

**Why this priority**: See who did what and when, with permitted change detail.  
**Independent test**: Sign in as admin and view a mixed set of security, disruption and network entries.

1. **Given** an administrator and mixed audit entries, **when** the page loads, **then** time with Lisbon offset, actor, event and available subject and change values are readable without enrichment.
2. **Given** missing optional values, passenger identities, failed sign-in fingerprints or a repeated DST hour, **when** rows render, **then** absent data stays absent, fingerprints stay opaque and distinct offsets remain visible.
3. **Given** anonymous, expired, operator, passenger or device access, **when** the page or API is entered directly, **then** audit data is refused. No audit request is issued by an operator view.

### User Story 2 - Filter and page without losing context (Priority: P2)

**Why this priority**: Investigate a specific actor, subject, event kind or period across pages.  
**Independent test**: Apply combined filters to a multi-page fixture and recover from a failed subsequent fetch.

1. **Given** several matching pages, **when** administrators traverse them, **then** the UI uses each returned cursor once per successful navigation, honors the applied filter set and ends when the cursor is absent.
2. **Given** a filter change, late response, refresh or repeated paging click, **when** views load, **then** stale data cannot mix with results for a new query and refresh starts from the first page.
3. **Given** a rejected query or failed read, **when** a user corrects filters or retries, **then** validation and availability stay distinct from a genuinely empty result and the same valid page can be retried.

### Edge Cases

Store filters and results only in page/session memory. A failed next page can retry the same cursor. An authentication or permission failure clears restricted rows immediately.

## Requirements

### Functional Requirements

- **F1**: Restrict audit navigation, direct access, fetching and display to administrator sessions.
- **F2**: Render only projected fields and serve date/time, event kind and change context without disclosing secrets.
- **F3**: Support exact actor/subject, kind and time bounds, opaque cursor paging, filter reset and recoverable reads.

Primary requirement: **FR-41, FR-46**. Supporting traceability: FR-43, NFR-02/03/04/11 and PROC-01. See [project requirements](../../docs/requirements.md).

### Key Entities

Audit entry, actor, optional subject and change values, applied filter set, cursor.

## Success Criteria

- **SC-001**: Admin UI can traverse a multi-page fixture with every expected row displayed once under fixed filters; new head inserts do not disrupt paging of already committed rows.
- **SC-002**: Operator/passenger/device/anonymous scenarios and session loss expose no restricted rows.
- **SC-003**: Combined filters, empty results, invalid input and failed reads have independently verifiable screen states.

## Assumptions

Read-only admin page. Adding event writers, exports and operator/passenger history views is outside this slice. FR-41 coverage here is visibility of existing persisted entries.

## Clarifications

### 2026-12-05 — Source review

- Audit administrator access is separate from ordinary staff access. Operators have operational history through other features.
- Use exact identifiers, including server-returned attempted-email fingerprint where present, and the merged event-kind set. Network changes expose audit summaries.
- The API uses descending ID and an opaque next cursor. Labels are context from the server and optional. A refresh starts a new traversal.

- The shared #59 shell guards administrator access to the direct audit route before the module fetches data. Focused reuse of the relevant #59 changes is the shared integration scope. Existing fleet, devices and session behavior remain part of the shell acceptance. [User decisions](handoff.md).

Sources and open points are in [research.md](research.md) and [contracts/backend.md](contracts/backend.md). These are findings from the base and proposed UI choices awaiting team review. The shell decision is a confirmed scope input. Independent review remains pending.
