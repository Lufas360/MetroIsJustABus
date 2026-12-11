# Specification Quality Checklist: Occupancy

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-04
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

- Validated once on 2026-12-04; all items pass.
- Telemetry field names (`passenger_count`, `recorded_at`, sequence), event identity and "same
  transaction" wording appear on purpose: they are the agreed 003/004 contract terms and the
  constitution IV rule, used the same way in the 004 and 005 specs. Route paths appear only in the
  inputs table (existing access-matrix rows) and in OCC-019 (new rows to review).
- No clarification markers. ASM-02 (occupancy starts at zero per bus per trip) and ASM-03 (only
  administrators change capacity) were accepted by the owner at spec review on 2026-12-05, which
  also fixed OCC-012 to the capacity in effect at the `recorded_at` of the bus's first count.
- External dependencies still open: 003 contracts and retention (PR #52, #57) and 007 validations
  (PR #77 stack, needed only for OCC-018 and the SC-005 end-to-end check).
