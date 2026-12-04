# Specification Quality Checklist: Disruptions and Network Editing

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-11-28
**Feature**: [spec.md](../spec.md)

## Content Quality

- [x] No implementation details (languages, frameworks, APIs)
- [x] Focused on user value and business needs
- [x] Written for non-technical stakeholders
- [x] All mandatory sections completed

## Requirement Completeness

- [x] No [NEEDS CLARIFICATION] markers remain
- [x] Requirements are testable and unambiguous
- [x] Success criteria are measurable
- [x] Success criteria are technology-agnostic (no implementation details)
- [x] All acceptance scenarios are defined
- [x] Edge cases are identified
- [x] Scope is clearly bounded
- [x] Dependencies and assumptions identified

## Feature Readiness

- [x] All functional requirements have clear acceptance criteria
- [x] User scenarios cover primary flows
- [x] Feature meets measurable outcomes defined in Success Criteria
- [x] No implementation details leak into specification

## Notes

- Iteration 1, 2026-11-28: three markers left for the owner (NED-009, DIS-004, DIS-005).
- Iteration 2, 2026-11-28: owner answered Q1 A, Q2 A with a 5-minute configurable hold, Q3 A;
  recorded in Clarifications and in NED-009, DIS-004 (with the timetable justification) and DIS-005.
  Added Story 1 scenarios 10 and 11, SC-010 and ASM-13. The interval figures in DIS-004 (979
  official trips, 14,483 intervals, median 82 s, 99% at most 296 s, longest 392 s) were recomputed
  from `services/core-api/data/network/snapshot.json`. All items pass.
- Iteration 3, 2026-11-29 (owner's spec review): only a dismissal stops new automatic disruptions
  (DIS-010, ASM-04 confirmed); DIS-003 is now "at most one open automatic disruption per dated
  trip", with a crossing defined and Story 3 scenario 13 for an operator close followed by a new
  delay; `DisruptionChanged` gains optional `starts_at` and `ends_at`, version 1 (DIS-015, DIS-016,
  ASM-06, "Upcoming disruption" edge case); ASM-08 marked to confirm with André (009); NED-002 no
  longer requires restoring; SC-002 is an illustrative target by analogy with D-18, measured or
  recorded as not measured. Unchanged on purpose: after an automatic close, a later crossing still
  reopens the same disruption. All items pass.
- Iteration 4, 2026-11-29 (owner's correction): a takeover no longer lets a crossing open a new
  automatic disruption while the taken-over one is active; only after it closes can one open
  (DIS-003, DIS-010, Story 3 scenario 4, Clarifications 2026-11-29, edge cases). The case with two
  active disruptions on one trip is removed. Reopening the same disruption after a completed hold is
  confirmed. All items pass.
- Iteration 5, 2026-11-29: `/speckit-clarify` asked five questions (NED-003, DIS-026, DIS-019,
  DIS-009, DIS-027). Owner decisions afterwards: an operator cancellation or delay becoming active
  on a trip closes its open automatic disruption (DIS-028, Story 3 scenario 16); a not-started or
  ended operator disruption does not block automatic ones (confirmed); passenger wording belongs to
  009 and any backend description is English (ASM-07, DIS-020, Story 2 scenario 4). All items pass.
- Fixed in iteration 1: DIS-011 said the operator wins "whatever order", which contradicted the edge
  case where a telemetry close applied first makes the operator's edit outdated. DIS-011 now applies
  changes one at a time and stops telemetry only after a staff change is applied. Two duplicate
  markers in Stories 1 and 4 now point to DIS-004 and NED-009.
- Contract names (`DisruptionChanged`, statuses, 004 feed entries, outbox) are kept on purpose: they
  are the owner's decisions and the inputs of 004 and 008, as in the 004 spec. No language,
  framework, storage or route shape is chosen here.
