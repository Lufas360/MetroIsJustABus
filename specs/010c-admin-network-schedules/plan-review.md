# Plan and Contract Review Brief

**Prepared** 2026-12-05. Owner authorized implementation with independent teammate review on the implementation PRs. [Implementation handoff](handoff.md).

## Scope approval

> network and schedule editor: operators and admins manage lines, stops, variants, timetables, and trips, and complete staff search is required for the first release — Approve

The 010 owner then instructed the coordinator to begin implementation immediately for all three approved slices. Source is the owner direction relayed in Orca dispatch `ctx_ac362c0e888b`. This authorizes implementation. Independent review remains pending, and no workflow gate responses were submitted.

## Producer review

Review [plan.md](plan.md), the constitution check, existing 005 detail/edit/retire consumption and the [staff search contract](contracts/staff-search-proposal.md). Confirm the five 002 access rows, complete search outside public service filters, errors, cursor shape, tests and compatibility. Review changes independently of the web feature. Recommended reviewers are the network and access owners, Simão and Miguel. No assignment has been accepted or recorded here.

## UI review

Review typed forms, loss and conflict recovery, role guard and the shared request type. The shell owner ports the relevant #59 changes and preserves existing fleet and device behavior. The shell owns real route registration and session teardown. André is a suggested web reviewer. [Join point](handoff.md).
