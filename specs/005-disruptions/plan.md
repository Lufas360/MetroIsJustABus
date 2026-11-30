# Implementation Plan: Disruptions and Network Editing

**Branch**: `005-disruptions` | **Date**: 2026-11-29 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/005-disruptions/spec.md`

**Status**: Draft. Not reviewed. The owners in [research.md](research.md) R17 review it at the Plan
gate.

## Summary

A `disruptions` module in `core-api` turns 004's per-trip delay feed into automatic disruptions and
lets staff create, edit, extend, close and dismiss disruptions, with operator changes taking
precedence. A background worker reads the feed with one cursor per dated trip, applies the 5-minute
open rule, the 5-minute close hold and the blocking rules, and publishes `DisruptionChanged` only
for passenger-visible changes, through the outbox, in change order. The event gains optional
`starts_at` and `ends_at` (version stays 1). Passengers read a public list with widened filters and
an "automatic disruptions may be out of date" flag; staff read everything with its history. Network
editing (FR-36) adds staff create, edit and retire routes for lines, stops, variants, timetables and
trips, validated by the 001 validator over the stored network, audited with full before and after
values, and kept across later snapshot loads. Decisions are in [research.md](research.md).

## Technical Context

**Language/Version**: Rust 1.93 (`rust-toolchain.toml`), edition 2024

**Primary Dependencies**: existing only (`axum`, `sqlx` 0.8.6, `async-nats`, `serde`, `chrono`,
`chrono-tz`, `sha2`, `uuid`); no new crate

**Storage**: PostgreSQL, `core` database. Migrations `0009_disruptions.sql` and
`0010_network_editing.sql` ([data-model.md](data-model.md)). Numbers chosen in research R15: `main`
ends at `0006`; `0007` is held by #66 (`0007_live_tracking.sql`) and #77
(`0007_ticket_validation.sql`), `0008` by #89 (`0008_stop_time_arrivals.sql`). Under the team rule
(007 plan, decision 9) whichever merges later renumbers, so 005 takes the next free numbers and
renumbers before merging if they are taken by then. Because `0009` creates a trigger on 004's
`trip_delay_log`, 005's migrations are always numbered after 004's, whatever renumbering happens

**Testing**: `#[sqlx::test]` integration binaries in `services/core-api/tests/` (`disruptions_auto`,
`disruptions_feed`, `disruptions_operator`, `disruptions_read`, `disruptions_events`,
`network_edit`, plus new rows in `access_matrix`); 004's `live` test binary run with `0009` applied
(R2); unit tests for the state machine and filters; contract tests in `crates/contracts`;
`scripts/disruptions_e2e.py` on Compose ([quickstart.md](quickstart.md))

**Target Platform**: Linux containers via Compose (NFR-07)

**Project Type**: multi-service backend plus web SPA (existing workspace); this feature changes
`core-api` and `crates/contracts`

**Performance Goals**: SC-002, an automatic disruption listed within 10 seconds of its stop event
(illustrative, by analogy with D-18; measured in the e2e run or recorded as not measured). Worker
pass about every second. Passenger reads under NFR-12's 95% within 500 ms, not measured until 015

**Constraints**: event change additive only (version 1); `/readyz` unaffected by disruption
processing (NFR-10, DIS-027); one transaction per change with cursor, outbox and audit (NFR-03);
the pending-mark trigger adds one upsert to each 004 delay-log insert and must not break 004 (R2);
the 001 consultation contract changes only additively; no parsing of dated trip ids

**Scale/Scope**: about 1,000 official or 3,800 derived trips a day at most, so up to a few thousand
feed entries a day; disruptions in the tens a day; staff edits rare (estimates, not measured)

## Constitution Check (constitution 1.2.0)

*GATE: before research.*

| Principle | Check | Result |
| --- | --- | --- |
| I. Independent components | All new code is in `core-api` and its contract crate. Notifications only consumes the event; it needs no `core-api` process or schema. The feed is a table in `core-api`'s own database (research R1) | Pass |
| II. Traceability, honest status | Every requirement cites FR-02, FR-14, FR-36 or FR-37 and the owner decisions with dates. Proposed values (lag threshold 60 s) are marked as planning choices, not stakeholder figures; the snapshot interval figures behind the 5-minute hold were recomputed from the committed snapshot | Pass |
| III. Contract-first | [contracts/](contracts/) are written before code: the disruption API, the network-editing API, the event change and 23 new access-matrix rows. The event change is additive under `crates/contracts/src/lib.rs`. Producer tests here; 008's consumer test of the new fields is Ivo's, and its existence is recorded in the PR (T043); approvals listed in research R17 | Pass, pending approvals; if implementation starts before the T001 approvals are in, **deliberate deviation** in Complexity Tracking |
| IV. Failure-aware correctness | Concurrency (row locks, versions, partial unique index, `SKIP LOCKED`, the conditional clear of the pending mark), duplicates (per-trip cursors, idempotency key, no-op repeats), timeouts and retries (`503`, worker retry), outages (broker down, database down, core restart, backlog catch-up with net publishing) each have tests in [quickstart.md](quickstart.md) 2 to 6 | Pass |
| V. Verified AI development | One `ai-log.csv` row per PR with the real checks; owner review of spec and plan recorded | Pass |

*Re-check after Phase 1 design*: unchanged. The design adds no component, no new crate and no
breaking contract change. Two items need other owners: the widening of `audit_log.subject_kind`
(013, Miguel) and the new access-matrix rows (002, Miguel).

## Project Structure

### Documentation (this feature)

```text
specs/005-disruptions/
├── spec.md
├── plan.md              # this file
├── research.md          # R1 to R17
├── data-model.md        # migrations 0009 and 0010
├── quickstart.md        # validation guide
├── contracts/
│   ├── http-api.md          # disruptions: passenger and staff routes
│   ├── events.md            # DisruptionChanged publication rules and new fields
│   └── network-editing.md   # FR-36 staff routes and the additive 001 change
├── checklists/requirements.md
└── tasks.md             # dependency-ordered tasks (/speckit-tasks)
```

### Source Code (repository root)

```text
crates/contracts/src/
├── core_events.rs           # DisruptionChanged: starts_at, ends_at (optional)
├── disruptions.rs           # new: request and answer bodies of contracts/http-api.md
├── network_edit.rs          # new: bodies of contracts/network-editing.md
└── auth.rs                  # SecurityEventKind: 7 new kinds and constructors (research R8)

services/core-api/
├── migrations/
│   ├── 0009_disruptions.sql
│   └── 0010_network_editing.sql
├── src/
│   ├── disruptions/
│   │   ├── mod.rs           # types, configuration (research R16)
│   │   ├── rules.rs         # pure state machine: crossings, hold, blocking (research R3, R4)
│   │   ├── store.rs         # rows, locks, history, net publishing, outbox rows
│   │   ├── worker.rs        # feed passes and timers; processing status (research R2, R10)
│   │   └── handlers.rs      # passenger and staff routes
│   ├── network/
│   │   ├── edit.rs          # new: staff create, edit, retire (research R11, R13)
│   │   ├── load.rs          # retire only snapshot-origin rows; refuse conflicting loads (R12)
│   │   ├── validate.rs      # rules flag for staff edits (skips check_lines only)
│   │   └── query.rs         # lines.in_service; sources answer gains staff_edits (R14)
│   ├── outbox.rs            # enqueue_now: created_at after the lock (research R7)
│   ├── audit.rs             # subject kinds for the new event kinds
│   ├── access.rs            # new rows; scaffold POST /admin/schedules removed
│   └── main.rs              # start disruptions::worker
└── tests/
    ├── disruptions_auto.rs
    ├── disruptions_feed.rs
    ├── disruptions_operator.rs
    ├── disruptions_read.rs
    ├── disruptions_events.rs
    └── network_edit.rs

scripts/disruptions_e2e.py
specs/002-auth-roles-devices/contracts/access-matrix.md   # rows for the new routes
```

**Structure Decision**: the existing workspace layout. The disruption rules are a pure module
(`rules.rs`) so the threshold, hold and blocking cases are unit-tested without a database, and the
store applies its result in one transaction.

**Change to 004's contract**: 004's `specs/004-live-tracking-delays/contracts/delay-feed.md` gains
one line: "each insert into `trip_delay_log` also marks its dated trip pending for 005, in the same
transaction (005 migration `0009`)". It is added on the 004 branch at its final rebase, not from
this branch, because the 004 branch is not applied here (research R2).

**Stacking**: as 004 did with #65 (documents) and #66 (code), 005 is one stack above 004:
`004-live-tracking-delays-impl` (#66) → `005-disruptions` (this spec, plan, tasks and contracts) →
`005-disruptions-impl` (code). The 005 documents PR has the 004 branch as its base, and the code PR
sits above it, so `specs/005-disruptions/` stays in the workspace while coding. The documents are on
`005-disruptions` based on `main` today; the restacking happens at tasks.md T002, after the
documents are committed. Implementation starts before 004 is Built (deviation in Complexity
Tracking); if 004 changes before merging, 005 is rebased onto it. US4 starts after #89 merges.

## Decisions for the Plan gate

Choices made while planning that reviewers may overrule:

1. **Pending mark written by a trigger on 004's `trip_delay_log`** (R2): each insert marks its dated
   trip in `disruption_feed_pending` in 004's own transaction; 005 reads a marked trip up to its
   `latest_seq` in one transaction and clears the mark only if nothing newer arrived. No time
   window, so a stop of any length loses nothing; the migration backfills marks for the existing
   feed. The trigger runs inside 004's transaction, so a failing mark table fails 004's telemetry
   processing until fixed; 004's `live` tests must pass with `0009` applied. `first_pending_at`
   gives DIS-027's lag (R10).
2. **Net publishing per batch** (R3): after an outage, a delay that opened and closed in the backlog
   publishes nothing.
3. **Taken-over disruptions keep `origin = automatic`**, so the unique index also blocks new
   automatic disruptions while one is active (R4).
4. **Outbox rows timestamped after the lock** (`enqueue_now`, R7), for per-disruption order.
5. **Audit subject kinds widened** in `audit_log` and full network values in `network_edits` (R8).
6. **No delay figure in the passenger list** (R9); staff see the last applied delay.
7. **Lag threshold 60 seconds** (R10), configurable.
8. **Network edits validated over the whole stored network** (R11), cost not measured.
9. **A snapshot that would orphan staff items is refused** (R12).
10. **`POST /api/v1/admin/schedules` removed** in favour of trip and timetable routes (R13).
11. **Migration numbers `0009` and `0010`** (R15), renumbered before merging if taken.
12. **An automatic disruption is never announced after the fact** (R3 "Never published yet"): one
    that closes before its first publication publishes nothing and stays out of the passenger list;
    a delay that crosses and returns within one worker pass is therefore not announced. Staff still
    see it.

## Complexity Tracking

| Violation | Why needed | Simpler alternative rejected because |
| --- | --- | --- |
| Team plan gate: 005 "Start after: 004 Built". Implementation starts stacked on `004-live-tracking-delays-impl` (#66) while 004 is not Built | A decision by the owner (2026-11-29): 004 waits on another owner's review of its PR, and 005 is the same owner's next feature. The stack keeps 005 above its dependency (constitution workflow), and if 004 changes before merging, 005 is rebased onto it. 005 does not merge before 004 | Waiting for 004 to be Built would stop 005 while 004's only remaining step is another owner's review |
| Constitution III requires contracts "agreed before implementation". The deviation lasts until one approving review is in (T001, team plan H4, #88): until then the access-matrix rows, the audit subject widening, the event fields and the passenger and staff routes are implemented before agreement | A deliberate decision by the owner, as in 001 and 001b: the gate is on merging, so work continues on the branch while the review is awaited, and nothing merges until one approving review is in (H4). The owners T001 names (Miguel, Ivo, André, Luís; research R17) are asked to check their parts. Each PR description states the deviation and which of those checks are still open (constitution Governance) | Holding all implementation until the review is in would stop the branch while the reviewers are on their own features |

The second row is deleted once the approving review of T001 is in.
