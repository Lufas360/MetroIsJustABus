# Research: Disruptions and Network Editing

Decisions taken while planning feature 005. Each one names the requirement it serves, why it was
chosen, and what else was considered. Nothing here is measured unless it says so; prototype costs
are estimates.

Inputs read: the spec, constitution 1.2.0, `services/core-api/src/{outbox,audit,access,http}.rs`,
`services/core-api/src/network/{load,validate,snapshot}.rs`, migrations `0001` to `0006` on `main`,
`0007_live_tracking.sql` and `live/store.rs` on `004-live-tracking-delays-impl` (#66),
`0008_stop_time_arrivals.sql` on `001b-arrival-departure` (#89), `0007_ticket_validation.sql` and
the 007 plan on `007-qr-validation` (#77), the 004 delay-feed contract (#65), the 008 events
contract (#83), the 013 audit contracts, `crates/contracts/src/{core_events,audit,auth,api,lib}.rs`.

## R1. Where 005 runs

- **Decision**: a `disruptions` module in `core-api`, with its HTTP handlers and one background task
  (`disruptions::worker`) started next to the outbox relay. The task runs a pass about every second:
  read the delay feed (R2), then apply due timers (hold ends, period starts and ends, R4).
- **Rationale**: the delay feed is a table in the `core` database (spec ASM-02, 004 delay-feed
  contract), and every disruption change must commit with its cursor, outbox row and audit entry
  (DIS-006, DIS-014). A separate process would need a network interface for the feed, which 004 does
  not offer. The notifications service stays independent: it only consumes the event (constitution
  I).
- **Alternatives**: a separate service (needs a feed API and a second database connection to the
  same schema, which constitution I forbids); doing the work inside 004's telemetry transaction
  (couples 004 to disruption rules and makes 004 slower under NFR-12 load).

## R2. Reading the 004 delay feed

- **Decision**: a pending mark per dated trip, written in 004's own transaction, plus one cursor per
  dated trip.
  1. **Mark**: migration `0009` creates `disruption_feed_pending (dated_trip_id PK, latest_seq,
     first_pending_at)` and an `AFTER INSERT ... FOR EACH ROW` trigger on 004's `trip_delay_log`
     that upserts the entry's trip: a new row takes `latest_seq = NEW.seq` and
     `first_pending_at = NEW.created_at`; an existing row keeps `first_pending_at` and sets
     `latest_seq = greatest(latest_seq, NEW.seq)`. A row exists only while the trip has unread
     entries.
  2. **Discovery**: each pass reads `disruption_feed_pending` ordered by `first_pending_at`. There
     is no time window: an entry is found however long processing was stopped.
  3. **Per trip, one transaction**: insert the cursor row if missing and lock it with
     `SELECT ... FOR UPDATE SKIP LOCKED` (a trip another process holds is skipped this pass); read
     the trip's entries with `live::store::delay_log_after` from the cursor, repeating until no
     entry is left, so the whole backlog of the trip up to its `latest_seq` is applied at once (R3);
     advance the cursor; then, as the last statement before commit,
     `DELETE FROM disruption_feed_pending WHERE dated_trip_id = $1 AND latest_seq <= $cursor`. If
     that deletes nothing, a newer entry committed meanwhile: the row stays and its
     `first_pending_at` is set to the `created_at` of the first entry above the cursor, so DIS-027
     measures the oldest entry still unread, not one already applied.
  4. **Backfill**: `0009` inserts a mark for every trip already in `trip_delay_log`
     (`max(seq)`, `min(created_at)`), so the first deployment applies the whole existing feed. The
     statement is a SQL function `disruption_feed_backfill()` that the migration calls, so a test
     can call it directly after inserting entries instead of applying migrations in two steps. Net
     publishing (R3) keeps trips that already ended from producing events; their disruptions enter
     the history (FR-45). Until that backlog is applied, DIS-027 correctly reports processing as
     behind.
- **Races**: an entry and its mark commit or roll back together. The dangerous interleaving is 005
  reading up to seq 10 while 004 commits seq 11 and 005 then clears the mark. The `DELETE` waits for
  004's row lock and, under READ COMMITTED, rechecks its `WHERE` on the committed row: `latest_seq`
  is 11, above the cursor, so the mark stays and seq 11 is read next pass. If 004's insert creates
  the mark row after 005's delete, the row is new and found next pass.
- **Lock order**: 004 takes `vehicle_live`, then `live_trips`, then (through the trigger) the mark
  row. 005 takes its cursor row, then disruption rows, and touches the mark row only in its last
  statement. 005 never locks a 004 table, so the two cannot wait on each other in a cycle. 005 does
  not lock the mark row earlier, which would make 004's telemetry transaction for that trip wait for
  005's whole transaction.
- **Coupling, recorded on purpose**: the trigger runs inside 004's transaction. If the mark table
  fails (for example it is missing or locked), 004's telemetry transaction fails and its message is
  redelivered, so live delays stop until it is fixed. The trigger is one upsert into a table with
  no other writer, so the risk is low. It is covered by a test: 004's own test binary
  (`cargo test -p core-api --test live`) must pass with `0009` applied, on the branch stacked on 004
  ([quickstart.md](quickstart.md) 1).
- **004 contract**: 004's `contracts/delay-feed.md` gains one line, "each insert into
  `trip_delay_log` also marks its dated trip pending for 005, in the same transaction (005
  migration `0009`)". It is added on the 004 branch at its final rebase, not from this branch
  (plan.md).
- **Alternatives**:
  - A 48-hour discovery window on `created_at` (the previous draft): a proposed number, and after a
    stop longer than the window an open automatic disruption never closes, because its later
    entries fall outside it.
  - Discovery by service date (today and yesterday, plus trips with an open automatic disruption or
    a pending hold): closes open disruptions, but still loses entries of older service dates from
    the history, probes thousands of trips per pass, and depends on `live_trips` columns that the
    delay-feed contract does not promise.
  - A `last_log_seq` column kept by 004 in `live_trips`, with 005's cursor in the same row and a
    partial index on `last_log_seq > cursor`: no trigger, but it changes 004's code (#66) and makes
    005 write to 004's busiest table under the lock telemetry uses.
  - A safe global cursor from transaction ids (`pg_current_xact_id()` per entry, read below
    `pg_snapshot_xmin`): correct, but changes 004's schema and is hard to explain and test at this
    scale.
  - `LISTEN/NOTIFY`: may later wake the worker early, never as the source of truth.

## R3. Applying entries: crossings, hold and net publishing

- **Decision**: entries of one trip are applied in `seq` order to an in-memory state that starts
  from the stored disruption, then the result is written once:
  - A **crossing** is an entry whose `delay_seconds` is above 300 while the previous known delay was
    300 or less or unknown (DIS-003). `trip_ended` with `silence` or `vehicle_moved_on` makes the
    previous delay unknown (owner decision 2026-11-29), so the `trip_activated` that follows is a
    crossing when it is above 300: within the hold it cancels the close, after the hold it reopens
    the disruption. `trip_ended` with `last_stop` keeps the last delay.
  - **Open or reopen** on a crossing, unless DIS-026 or a dismissal blocks it (R4). Reopen reuses
    the last automatic disruption of that dated trip when it was closed by telemetry (hold end or
    last stop) and never taken over; otherwise a new disruption is created. A reopen sets
    `starts_at` to the reopening entry's `created_at` and clears `ends_at`; the earlier period stays
    in `disruption_changes` (owner decision at analysis, 2026-11-29).
  - **Hold** (DIS-004): a delay at or below 300, or `trip_ended` with `silence` or
    `vehicle_moved_on`, sets `close_pending_since` to the entry's `created_at`; a later crossing
    clears it. `trip_ended` with `last_stop` closes at once.
  - During a batch, a pending close whose hold has passed before the next entry's `created_at` takes
    effect at that point, so a long gap inside a backlog closes and may reopen the same disruption.
  - **Net publishing** (DIS-007): after the batch, the stored state is compared with the state of
    the last published event of that disruption (`published_*` columns). An event is enqueued only
    if status, period or scopes differ. A delay-only change updates `delay_seconds` and publishes
    nothing (DIS-015).
  - **Never published yet**: a disruption with no published event is published only when the batch
    ends with it active and no close pending. If the batch ends with a close pending, nothing is
    published: a later crossing cancels the hold and publishes `active`, and a completed hold closes
    it with no event at all. Without this rule a backlog ending with the delay back under 5 minutes
    would publish `active` and, a hold later, `closed`, telling passengers about a delay that had
    already ended (Story 1 scenario 7, DIS-007).
  - The worker's timer step closes disruptions whose `close_pending_since` is older than the hold,
    using the database clock (`now()`), and publishes the closed event then if it had been
    published (DIS-007).
- **Rationale**: one write per trip and pass keeps the transaction short. A pass applies all of a
  trip's unread entries at once (R2), so a backlog is never published in pieces: splitting it would
  publish `active` and then `closed` for a delay that had already ended, against DIS-007. Using
  entry times inside a batch and the database clock for live timers gives the same result live and
  after an outage, which is what Story 1 scenarios 7, 10 and 11 test.
- **Alternatives**: a timer per entry (needs a scheduler that survives restarts); publishing every
  intermediate state (contradicts DIS-007 and the owner's PR #83 answer 2).

## R4. Blocking rules and timers

- **Decision**:
  - **One open automatic disruption per dated trip**: a partial unique index on
    `disruptions (dated_trip_id) WHERE origin = 'automatic' AND status = 'active'`. A taken-over
    disruption keeps `origin = 'automatic'`, so while it is active the index also stops a new one,
    as the owner decided for takeovers (DIS-003, DIS-010).
  - **Dismissal**: a crossing never opens anything for a dated trip that has a dismissed disruption
    of origin automatic (DIS-010). Dismissal is final (DIS-009): every staff write on a dismissed
    row answers `409 dismissed_is_final`.
  - **Operator cancellation or delay on the trip** (DIS-026): a crossing opens nothing when an
    active operator disruption of kind `cancellation` or `delay` has a `trip` scope equal to the
    trip's planned trip id (from `live_trips.planned_trip_id`) and `starts_at <= t < ends_at` (or no
    end), where `t` is the entry's `created_at`.
  - **Replacement** (DIS-028): when such an operator disruption becomes active, the same
    transaction closes every active automatic disruption, never taken over, of a dated trip of that
    planned trip, whether the trip is still running or has ended and is in its hold, with cause
    `replaced_by` and the operator disruption's id. An automatic disruption is active only for a
    recent trip (it closes at the last stop or after the hold), so another day's disruption is not
    affected. "Becomes active" is the create or edit when `starts_at <= now()`, or the worker's
    timer step when `starts_at` is reached (`start_applied = false`).
  - **Period end** (DIS-012): the timer step closes active disruptions with `ends_at <= now()`.
- **Rationale**: the database enforces the uniqueness that concurrency could otherwise break; the
  remaining rules are checks inside the transaction that holds the trip's cursor lock and the
  disruption row lock.
- **Planned trip id**: taken from `live_trips.planned_trip_id`, never by splitting the dated trip id
  (spec edge case, 001 identifiers rule).

## R5. Concurrency and operator precedence

- **Decision**: every writer, staff or worker, takes the disruption row with
  `SELECT ... FOR UPDATE`. `version` is bumped by every staff change and by every worker change to a
  field staff can edit or to the status (open, close, reopen, replacement). A worker change of only
  `delay_seconds` or `close_pending_since` does not bump it, so an operator acting on a late bus is
  not refused at every stop (about every 82 seconds, the median interval of the official timetable,
  spec DIS-004); the staff answer still shows the latest delay (analysis 2026-11-29, DIS-011). Staff
  requests carry `expected_version`; a mismatch answers `409 version_conflict` with the current
  disruption, so the operator sees what changed (DIS-011, Story 3 scenario 11). The worker's feed
  processing never changes a row with `operator_controlled = true` (DIS-010); only its timer step
  closes one at its period end or marks its start applied (DIS-012, DIS-028). A staff write sets
  `operator_controlled = true` and `source = operator` on an automatic disruption, and clears
  `close_pending_since`, since telemetry no longer controls it; an edit or extension of an automatic
  disruption never published is then active with no close pending and is published. A close or
  dismissal of one never published publishes nothing (DIS-007).
- **Reactivation conflict** (owner decision at analysis, 2026-11-29): reactivating a closed
  automatic disruption while a newer automatic disruption of the same dated trip is active answers
  `409 automatic_already_open` with the newer one's id, and changes nothing. The partial unique
  index of R4 would refuse it anyway; the check runs first so the answer names the newer one.
- **Retries**: a repeated edit whose values equal the stored ones answers `200` with the stored
  disruption, writes nothing and publishes nothing, even when its `expected_version` is now old
  (DIS-013, AUD rule "changes, not requests").
- **Lock order**: cursor row, then disruption rows by id. Staff writes lock only disruption rows.
  A deadlock that still happens fails the transaction; the worker retries next pass and a staff
  request answers `503` and can be retried.
- **Alternatives**: last-writer-wins (loses operator edits, against FR-14); serializable isolation
  everywhere (more retries for the same result).

## R6. Idempotent staff creation

- **Decision**: `POST /api/v1/admin/disruptions` requires an `Idempotency-Key` header (UUID), as
  `POST /api/v1/orders` does (`contracts::api::IDEMPOTENCY_KEY_HEADER`). The key, the creating
  account and a SHA-256 of the canonical request body are stored on the disruption, unique per
  account and key. A repeat with the same body answers `200` with the stored disruption and writes
  nothing; a different body answers `409 idempotency_conflict`. Close, dismiss and edits are
  naturally idempotent (R5). Network items are created with a staff-chosen id (R11), which is their
  key.
- **Alternatives**: client-chosen disruption ids (the same effect, but leaks id generation to 010).

## R7. `DisruptionChanged` additions and ordering

- **Decision**: add to `contracts::core_events::DisruptionChanged`:
  `starts_at: Option<DateTime<Utc>>` and `ends_at: Option<DateTime<Utc>>`, both
  `#[serde(default, skip_serializing_if = "Option::is_none")]`. `VERSION` stays `1`, as
  `crates/contracts/src/lib.rs` prescribes for optional fields. 005 always sets `starts_at`.
  The event is built from the stored row after the change; `delay_minutes` is
  `ceil(delay_seconds / 60)` at publication for `origin = automatic`, taken over or not, and `None`
  for `origin = operator`, which has no delay figure.
- **Ordering** (DIS-018): the relay publishes in `outbox.created_at` order, and `created_at`
  defaults to `now()`, the transaction start. Two transactions on one disruption can start in one
  order and take its lock in the other. 005 therefore inserts its outbox rows with
  `created_at = clock_timestamp()` after taking the disruption lock (a new `outbox::enqueue_now`
  next to `enqueue`), so publication order equals change order for one disruption.
- **Consumer effect**: wire-compatible (absent fields deserialize as `None`). Rust code that builds
  the struct with a literal must add the two fields; on #83 neither the notifications code nor its
  tests name the type today (`git grep DisruptionChanged` under `services/notifications` on
  `008-notifications-inbox`, 2026-11-29). 008 (Ivo) is told in the 005 pull request.
- **Alternatives**: a version 2 event (breaks 008 for no gain); adding a per-disruption sequence to
  the event so 008 can drop late duplicates (useful, not decided by the owner; left out).

## R8. Audit entries

- **Decision**: new `SecurityEventKind` variants with their constructors, as the 013 rule "Adding a
  kind later" prescribes: `disruption_created`, `disruption_edited`, `disruption_closed`,
  `disruption_dismissed`, `network_item_created`, `network_item_edited`, `network_item_retired`.
  `before` and `after` are the disruption's editable values (kind, scopes, period, description,
  status), at most 20 scopes and a description of at most 500 characters, which stays under the
  4096-byte cap.
- **Subject kinds**: `audit_log.subject_kind` accepts only `account`, `device`, `device_key`.
  Migration `0009` widens that `CHECK` to add `disruption`, and `0010` adds `line`, `stop`,
  `variant`, `timetable`, `trip`. This changes the 013 table, so it needs Miguel's review (013
  contract: "Widening an existing shape needs review from this feature's owner").
- **Network values over 4096 bytes**: a variant's shape and a trip's stop times can exceed the cap.
  The full values before and after go in `network_edits` (append-only, same guard as `audit_log`),
  and the audit entry's `before`/`after` hold a summary (`{"edit_id", "fields", "sha256"}`) that
  points to it. FR-41's before and after values are then complete across the two tables.
- **Alternatives**: raise the 4096-byte cap (changes 013's privacy and size reasoning); keep only
  digests (loses the values FR-41 asks for).

## R9. Passenger list and filters

- **Decision**: `GET /api/v1/disruptions` (P) returns active disruptions whose period has not ended,
  including upcoming ones, except automatic disruptions never published (`published_status IS NULL`,
  owner decision at analysis, 2026-11-29), so the list never shows a delay the events have not
  announced (staff lists show them). The list is ordered newest `starts_at` first and paged by an
  opaque cursor. One filter at a time: `line`, `stop` or `trip`; more than one answers
  `400 invalid_query`, as contracts/http-api.md states. The filter is widened over the in-service
  network in one `REPEATABLE READ, READ ONLY` transaction (DIS-019):
  - `stop=S`: scopes `stop S`, `line L` for lines with an in-service variant through S, and `trip T`
    for in-service planned trips with a stop time at S.
  - `line=L`: `line L`, its stops (in-service variants of L), its in-service planned trips.
  - `trip=T`: `trip T`, its line, the stops of its stop times.
  The automatic delay is not exposed in the passenger list (DIS-020): the fields `kind`, `source`,
  `origin`, period and scopes are enough for 009, and nothing can be read as the current delay.
  Generated descriptions are fixed English text (ASM-07).
- **Alternatives**: exact matching only (the owner chose widening); exposing `delay_minutes` with a
  label (009 could still show it as current).

## R10. Processing status (DIS-027)

- **Decision**: the worker writes `disruption_processing` (one row) at the end of each pass:
  `last_pass_at` and `last_entry_at` (when it last applied an entry). The oldest unread entry is
  `min(first_pending_at)` over `disruption_feed_pending` (R2), read through an index on that column.
  Processing counts as **behind or stopped** when `last_pass_at` is null, when
  `now() - last_pass_at > threshold`, or when `now() - min(first_pending_at) > threshold`. With
  nothing to process the pending table is empty and passes keep completing, so no notice appears
  with no buses. The passenger list carries `automatic_may_be_out_of_date: true` while behind; the
  staff list also carries `last_pass_at`, `last_entry_at` and `oldest_pending_at`
  (= `min(first_pending_at)`). Failures are logged with `tracing::warn!` and the reason. `/readyz`
  does not use it.
- **Why `first_pending_at` is exact**: it is the `created_at` of the oldest entry not yet applied,
  kept by the trigger and moved forward by 005 when it applies entries but a newer one arrived (R2
  step 3). It therefore measures real lag, including after a long stop, and costs one index read.
- **Threshold**: `DISRUPTIONS_LAG_THRESHOLD_SECONDS`, default 60. Chosen while planning: six times
  the 10-second illustrative target of SC-002, so a normal pass or a short database pause does not
  flash the notice. Not a stakeholder figure.
- **Alternatives**: a readiness check (takes all of `core-api` out of service, against NFR-10 and
  the owner's answer); scanning `trip_delay_log` on each read (a heavy query on a public route).

## R11. Validating network edits

- **Decision**: each edit runs in one transaction that takes the network load's advisory lock
  (`network::load::LOCK_KEY`), reads the stored network into a `Snapshot` value, applies the edit to
  it, and runs `network::validate` with a new rules flag `staff_edit = true`. That flag skips
  `check_lines` (NET-001 and "all five lines", Clarifications 2026-11-29) and nothing else. If any
  problem remains, the transaction rolls back and the answer is `422 validation_failed` with the
  same problem list the load reports (NED-003). Otherwise only the touched rows are written.
- **Rationale**: the same function that guards snapshots guards edits, so no rule can drift between
  the two. Holding the load's lock serialises edits with each other and with loads (NED-008,
  NET-025); readers already use `REPEATABLE READ` (001 research R9) and see the whole edit or none.
- **Cost**: reading about 3,800 trips and 61,000 stop times per edit is an estimate from the 001
  research, not measured. Staff edits are rare; NFR-12 targets reads, which are unaffected.
- **Alternatives**: scoped checks of the touched items only (faster, but a cross-item rule such as
  "each trip follows an existing variant" can be missed); database constraints only (cannot express
  the shape tolerance).

## R12. Staff edits and later snapshot loads (NED-009)

- **Decision**: `lines`, `stops`, `route_variants`, `timetables` and `planned_trips` gain
  `origin text NOT NULL DEFAULT 'snapshot' CHECK (origin IN ('snapshot', 'staff'))`; `lines` and
  `timetables` gain `in_service`. The load keeps upserting the items it contains (their `origin`
  becomes `snapshot`, so staff edits to them are overwritten), bumps `version` on every row whose
  values it changes, so a staff edit prepared before the load is refused as outdated instead of
  silently restoring older values (NED-008), and retires only absent items with
  `origin = 'snapshot'`. If the new snapshot retires an item that an in-service staff-created item
  uses (a stop of a staff variant, the variant of a staff trip), the load is refused with a problem
  naming both, as for any invalid snapshot, and the previous data stays.
- **Rationale**: matches the owner's answer (Q1, option A) and keeps NED-004's rule that nothing in
  service depends on a retired item. Refusing is how 001 already handles an inconsistent snapshot.
- **Open for review**: the alternative is to retire the dependent staff items with a system audit
  entry; that loses staff work silently, so it is not proposed.

## R13. Network editing interface

- **Decision**: per item kind (`lines`, `stops`, `variants`, `timetables`, `trips`) under
  `/api/v1/admin/`: `POST` creates with a staff-chosen id that follows the 001 identifier rules
  (NED-007; a repeat with identical content answers `200`, different content `409 already_exists`);
  `GET /{id}` returns the item with `version`, `origin` and `in_service`; `PUT /{id}` replaces its
  editable values with `expected_version`; `POST /{id}/retire` retires it (NED-002, NED-004:
  `409 in_use` with the users listed). A trip's stop times (departure and arrival, 001b) are part of
  the trip body, which is how "schedules" are edited. The scaffold `POST /api/v1/admin/schedules`
  row is replaced by the trip and timetable routes; `POST /api/v1/admin/lines` keeps its row.
- **Alternatives**: one generic `/admin/network/{kind}` route (harder to type and to authorise per
  kind later); keeping `/admin/schedules` as a batch endpoint (two ways to change the same rows).

## R14. Source record statement (NED-010)

- **Decision**: `GET /api/v1/network/sources` gains an additive `staff_edits` object:
  `{ "count": n, "last_edited_at": ..., "last_edited_local": ..., "note": "..." }` from
  `network_edits`, with a fixed English note that staff edits may have changed the loaded data and
  that the audit log records each one. `null` when there has been no edit. Additive under the 001
  contract rule; consumers are told in the PR.

## R15. Migration numbers

- **Decision**: `0009_disruptions.sql` and `0010_network_editing.sql`.
- **Rationale**: `main` ends at `0006_audit_log.sql`. Unmerged branches already hold `0007`
  (`0007_live_tracking.sql` on #66 and `0007_ticket_validation.sql` on #77) and `0008`
  (`0008_stop_time_arrivals.sql` on #89), checked on every remote branch on 2026-11-29. The team
  rule (007 plan, decision 9) is that whichever merges later renumbers its file, so 005 takes the
  next free numbers and renumbers before merging if another branch has taken them. Never renumber
  after merging.
- **Always after 004**: `0009` creates a trigger on 004's `trip_delay_log` (R2) and backfills from
  it, so 005's migrations MUST always be numbered after 004's `live_tracking` migration, whatever
  renumbering happens. If 004 is renumbered above `0009`, 005 renumbers above 004. The
  implementation branch is stacked on 004, so a test run applies them in that order. Starting
  before 004 is Built departs from the team plan's "Start after: 004 Built"; that deviation is
  recorded in plan.md Complexity Tracking.
- **Split**: the network part is a separate migration so it can slip to a later PR without touching
  the disruption tables.

## R16. Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `DISRUPTIONS_CLOSE_HOLD_SECONDS` | `300` | DIS-004 hold; owner's value, justified in the spec |
| `DISRUPTIONS_LAG_THRESHOLD_SECONDS` | `60` | DIS-027 threshold (R10), proposed while planning |

Invalid values stop `core-api` at startup with a message, as the 001 active-timetable setting does.
The 5-minute threshold of D-07 is a constant (spec ASM-03).

## R17. Approvals needed at the Plan gate

| Owner | Reviews | Why |
| --- | --- | --- |
| Miguel (002, 013) | new access-matrix rows; widening `audit_log.subject_kind`; new audit kinds | DIS-022; 013 rule on widening its shape |
| Ivo (008) | `starts_at` and `ends_at` on `DisruptionChanged`; publication rules | DIS-015, DIS-016 |
| André (009) | passenger list contract; ASM-07 and ASM-08 | DIS-019, DIS-020 |
| Luís (010) | staff disruption and network routes | FR-36, FR-37 admin pages |

One approval is enough to merge (team plan H4); the rows above say whose review each part needs.
