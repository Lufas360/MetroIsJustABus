# Quickstart: validating feature 005

How to show that disruptions and network editing work, once implemented. Nothing here has been run
yet; record real results in `docs/evidence/ai-log.csv`, and anything blocked by the environment as
unverified. Contracts: [http-api.md](contracts/http-api.md), [events.md](contracts/events.md),
[network-editing.md](contracts/network-editing.md). Tables: [data-model.md](data-model.md).

## Prerequisites

- 004 merged or this branch stacked on `004-live-tracking-delays-impl` (#66): `0009` creates a
  trigger on 004's `trip_delay_log` and backfills from it, and the worker calls
  `live::store::delay_log_after`. 005's migrations are numbered after 004's (research R15).
- 001b (#89) for arrival times in trip edits.
- Docker for `#[sqlx::test]` databases and Compose, as in the README.

## 1. Repository checks (constitution gate)

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
```

`cargo test --workspace` includes 004's `live` binary. Run it on its own as well, with `0009`
applied (every `#[sqlx::test]` database applies all migrations), and record the result: the
pending-mark trigger runs inside 004's transaction, so 004's tests must still pass (research R2).

```sh
cargo test -p core-api --test live --locked
```

## 2. Automatic disruptions (Story 1, SC-001, SC-004, SC-005, SC-010)

`cargo test -p core-api --test disruptions_auto` (scenario rows) and
`cargo test -p core-api --test disruptions_feed` (rows about the pending mark, the race, a long
stop, 150 entries, two workers, a crash and the backfill), both with `#[sqlx::test]`, writing
`trip_delay_log` entries directly and running one worker pass at a time:

| Case | Expected |
| --- | --- |
| delays 240, 301 | one automatic disruption, one `active` event, scope the planned trip id |
| 299, 300 | nothing opens; unknown and negative delays open nothing |
| 301, 360, 420 (20 changes above 300) | no event after the first |
| 301, 290, 305 within the hold | no close event |
| 301, 290, then hold passes (backdated `close_pending_since`) | one `closed` event; then 305 reopens the same id |
| 301 then `trip_ended last_stop` | closed at once |
| 301, `trip_ended silence`, `trip_activated` at 320 within the hold | nothing published |
| backlog: 301, 200, 400, 100 then hold passes, read in one batch | only the net change is published |
| backlog 301 then 250 read in one batch, hold still running, never published | nothing published; the hold completes with no event, or a later 320 publishes `active` (research R3) |
| no backlog: 301 then 250 applied in the same worker pass | nothing published, by design (DIS-007) |
| reopen after a completed hold | same id, `starts_at` = reopen time, `ends_at` cleared; the earlier period is in the history |
| the same entries read twice, and by two concurrent workers | one disruption, one event per change |
| crash before commit (drop the transaction) | cursor unchanged, mark kept; next pass applies once |
| an insert into `trip_delay_log` | the trip is marked pending in the same transaction; a rolled-back insert leaves no mark |
| 004 commits seq 11 while 005 has read up to 10 and clears the mark | the mark stays (`latest_seq` 11) and 11 is applied next pass; `first_pending_at` moves to 11's time |
| worker stopped, entries for an open automatic disruption committed days later (backdated `created_at`), worker restarted | the entries are applied and the disruption closes; nothing is lost to a time window |
| a trip with 150 unread entries | applied in one transaction; only the net change is published |
| migration on a database that already has feed entries | one mark per trip (`max(seq)`, `min(created_at)`); the first passes apply them, publish nothing for trips already ended, and report behind until done |

## 3. Operator precedence (Story 3, SC-003)

`cargo test -p core-api --test disruptions_operator`:

- edit an automatic disruption, then push the delay to 200: it stays active, `operator_controlled`.
- edit an automatic disruption never published while its hold runs: the hold is cleared and `active`
  is published; close or dismiss one never published: nothing is published (DIS-007, DIS-010).
- operator closes automatic A, a crossing opens B, then reactivating A answers
  `409 automatic_already_open` naming B, and nothing changes.
- no route deletes a disruption; `UPDATE` and `DELETE` on `disruption_changes` are refused by its
  guard (DIS-023).
- takeover active, crossing again: no new automatic disruption; operator closes it, crossing again:
  a new id opens.
- operator close of an automatic one, delay drops and rises: new automatic disruption (scenario 13).
- dismiss: final; `PUT`, `close` and reactivation answer `409 dismissed_is_final`; crossings open
  nothing for that dated trip.
- operator cancellation on the trip, started: crossings open nothing; an open automatic one closes
  with cause `replaced_by` (DIS-026, DIS-028). Upcoming or ended cancellation: no effect. Diversion
  or `other` on the trip, or anything on its line: automatic opens.
- telemetry close between an operator's read and save: `409 version_conflict`; a telemetry change of
  only the delay or the hold in between: the save applies (DIS-011).
- two operators save the same version: one `200`, one `409`.
- repeated create with the same `Idempotency-Key`: one disruption, one audit entry, one event;
  different body: `409 idempotency_conflict`.
- period end reached: closed, one event.

## 4. Passenger and staff views (Story 2, SC-006, SC-011)

`cargo test -p core-api --test disruptions_read`:

- filters by stop, line and trip include the related scopes and list each disruption once
  (Story 2 scenarios 2 and 3); two filters answer `400 invalid_query`.
- closed and dismissed are not listed; upcoming ones are; an automatic disruption never published is
  not listed to passengers but is listed to staff (DIS-019).
- no delay figure in the passenger body; markup in a description comes back unchanged as text.
- database stopped: `503 database_unavailable`, never an empty list; line and stop browsing tests
  still pass.
- `automatic_may_be_out_of_date`: false with an empty pending table; true after the threshold with
  the worker stopped or with a mark whose `first_pending_at` is older than the threshold; `/readyz`
  stays ready.
- access matrix test (`tests/access_matrix.rs`) covers every new row for anonymous, passenger,
  device, operator and admin callers.

## 5. Events (SC-009)

`cargo test -p contracts`: `DisruptionChanged` round-trips with and without `starts_at`/`ends_at`;
an old payload without them deserializes. `cargo test -p core-api --test disruptions_events`: outbox
rows of one disruption are published in change order; with NATS stopped, disruptions are still
created and listed, and every event is published after NATS returns (count before and after).

## 6. Network editing (Story 4, SC-007, SC-008)

`cargo test -p core-api --test network_edit`:

- create a stop and a variant through it; create a line (a sixth line is accepted); retire one of
  the five lines with no in-service variant.
- edit a trip's times: consultation shows them; stored 004 stop events keep their scheduled times.
  That later stop events compare with the new times is 004's behaviour, covered by 004's test
  `a_schedule_edit_never_changes_stored_events` (`services/core-api/tests/live/delay.rs`, #66).
- a stop time above 36:00:00 is refused with `422`.
- every 001 and 001b check refuses a bad edit with its problem list and no audit entry.
- retire a stop used by a variant: `409 in_use` listing the variant; retire a timetable used by
  in-service trips: `409 in_use` listing the trips.
- stale `expected_version`: `409`; repeat of an applied edit: `200`, nothing written.
- concurrent edit and consultation: the reader sees all or nothing.
- every applied edit: one audit entry and one `network_edits` row with full before and after.
- load a changed snapshot after staff edits: snapshot items take its values, staff items stay; a
  snapshot retiring a stop a staff variant uses is refused; reloading the same snapshot changes
  nothing; an edit read before a load that changed the item and saved after it answers
  `409 version_conflict`.
- `GET /api/v1/network/sources` shows `staff_edits` after the first edit.

## 7. End to end on Compose

```sh
docker compose up --build -d --wait
python3 scripts/smoke.py
python3 scripts/disruptions_e2e.py
```

`scripts/disruptions_e2e.py` (new): delay a bus by more than 5 minutes through the simulator control
API, then check the passenger list, the staff list and, with notifications running, the inbox entry
(008). It records the time from the stop event to the list entry for SC-002, or prints
`not measured` if a step cannot run. Images are tagged `metro-*:${IMAGE_TAG:-local}`
(`compose.yaml`), so when another branch's stack exists locally, use `--build`, a distinct project
name (`-p`) and a distinct `IMAGE_TAG`, or the run may use another branch's `core-api` image.
