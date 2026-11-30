# Data Model: Disruptions and Network Editing

Two migrations in `services/core-api/migrations/`, numbered as research R15 explains:
`0009_disruptions.sql` and `0010_network_editing.sql`. `0007` and `0008` are held by unmerged
branches (#66, #77, #89); whichever merges later renumbers. `0009` creates a trigger on 004's
`trip_delay_log` and backfills from it, so 005's migrations are always numbered after 004's
`live_tracking` migration, whatever renumbering happens (research R15).

All times are `timestamptz` (UTC, NFR-11). Rows of disruptions, their changes and network edits are
kept permanently (FR-45, DIS-023).

## 0009: disruptions

### `disruptions`

| Column | Type | Notes |
| --- | --- | --- |
| `id` | `uuid PRIMARY KEY` | |
| `origin` | `text NOT NULL` | `automatic` (opened by telemetry) or `operator` (created by staff); never changes |
| `source` | `text NOT NULL` | `telemetry` or `operator`; the event's `source`. Becomes `operator` on takeover |
| `operator_controlled` | `boolean NOT NULL DEFAULT false` | true for operator disruptions and for automatic ones an operator edited, extended, closed or dismissed (DIS-010) |
| `kind` | `text NOT NULL` | `delay`, `cancellation`, `diversion`, `other` |
| `status` | `text NOT NULL` | `active`, `closed`, `dismissed` |
| `starts_at` | `timestamptz NOT NULL` | automatic: when it opened, or the reopen time after a reopen |
| `ends_at` | `timestamptz NULL` | `CHECK (ends_at IS NULL OR ends_at > starts_at OR (origin = 'automatic' AND ends_at = starts_at))`: an automatic disruption can open and close at one instant, when 004 logs the delay and the last stop in one transaction; automatic: set when it closes, cleared by a reopen (the earlier period stays in `disruption_changes`) |
| `start_applied` | `boolean NOT NULL DEFAULT true` | `false` only for an operator cancellation or delay whose `starts_at` is still in the future, until the timer step applies DIS-028; `true` for every other disruption, automatic ones and diversions included (research R4) |
| `description` | `text NOT NULL` | 1 to 500 characters, plain text (DIS-008, DIS-025) |
| `dated_trip_id` | `text NULL` | automatic only; `CHECK ((origin = 'automatic') = (dated_trip_id IS NOT NULL))` |
| `delay_seconds` | `integer NULL` | automatic only: latest delay applied from the feed; never exposed to passengers (DIS-020) |
| `close_pending_since` | `timestamptz NULL` | start of the hold (DIS-004); null when no close is pending |
| `close_cause` | `text NULL` | `hold_end`, `last_stop`, `operator`, `period_end`, `replaced_by`; set with `status = closed` |
| `replaced_by` | `uuid NULL REFERENCES disruptions (id)` | with `close_cause = 'replaced_by'` |
| `version` | `integer NOT NULL DEFAULT 1` | bumped by every staff change and by worker changes to editable fields or status; not by changes of only `delay_seconds` or `close_pending_since` (research R5) |
| `created_by` | `uuid NULL REFERENCES accounts (id)` | operator disruptions |
| `idempotency_key` | `uuid NULL` | with `request_sha256`; `UNIQUE (created_by, idempotency_key)` (research R6) |
| `request_sha256` | `text NULL` | |
| `published_status`, `published_starts_at`, `published_ends_at`, `published_scopes` | nullable | what the last enqueued event said, for net publishing (DIS-007, research R3); `published_status` null means never published, and such an automatic disruption is not in the passenger list (DIS-019) |
| `created_at`, `updated_at` | `timestamptz NOT NULL` | |

Indexes:

- `UNIQUE (dated_trip_id) WHERE origin = 'automatic' AND status = 'active'`: at most one open
  automatic disruption per dated trip, taken over or not (DIS-003, DIS-010).
- `(dated_trip_id) WHERE origin = 'automatic' AND status = 'dismissed'`: dismissal block (DIS-010).
- `(status, starts_at)`, `(close_pending_since) WHERE close_pending_since IS NOT NULL`,
  `(ends_at) WHERE status = 'active'`, `(starts_at) WHERE NOT start_applied`: timer step.

### `disruption_scopes`

| Column | Type | Notes |
| --- | --- | --- |
| `disruption_id` | `uuid NOT NULL REFERENCES disruptions (id)` | |
| `kind` | `text NOT NULL` | `line`, `stop`, `trip` (planned trip id, DIS-017) |
| `target_id` | `text NOT NULL` | 001 identifier, 1 to 64 characters (`MAX_SCOPE_ID_CHARS`), which keeps the audit values under 4096 bytes |

`PRIMARY KEY (disruption_id, kind, target_id)`; index `(kind, target_id)` for filters. 1 to 20
scopes per disruption. Automatic disruptions have exactly one, `trip` (DIS-005).

### `disruption_changes` (history, append-only)

| Column | Type | Notes |
| --- | --- | --- |
| `id` | `bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY` | |
| `disruption_id` | `uuid NOT NULL REFERENCES disruptions (id)` | |
| `occurred_at` | `timestamptz NOT NULL` | |
| `cause` | `text NOT NULL` | `operator`, `delay_feed`, `hold_end`, `period_start`, `period_end`, `replaced_by` |
| `actor_id` | `uuid NULL` | operator account, with `cause = 'operator'` |
| `feed_seq` | `bigint NULL` | last feed entry of the batch, with `cause = 'delay_feed'` |
| `before`, `after` | `jsonb NULL` | editable values and status |
| `published` | `boolean NOT NULL` | whether this change enqueued an event |

Same append-only guard as `audit_log` (trigger refusing `UPDATE`, `DELETE`, `TRUNCATE`).

### `disruption_feed_cursors`

| Column | Type | Notes |
| --- | --- | --- |
| `dated_trip_id` | `text PRIMARY KEY` | |
| `last_seq` | `bigint NOT NULL` | last `trip_delay_log.seq` applied for this trip |
| `last_delay_seconds` | `integer NULL` | delay after `last_seq`, to detect crossings (research R3) |
| `updated_at` | `timestamptz NOT NULL` | |

Written in the same transaction as the disruption change it causes (DIS-006). Locked with
`FOR UPDATE SKIP LOCKED` so one process applies a trip at a time (research R2).

### `disruption_feed_pending` (research R2)

| Column | Type | Notes |
| --- | --- | --- |
| `dated_trip_id` | `text PRIMARY KEY` | a row exists only while the trip has unread feed entries |
| `latest_seq` | `bigint NOT NULL` | highest `trip_delay_log.seq` committed for the trip |
| `first_pending_at` | `timestamptz NOT NULL` | `created_at` of the oldest entry not yet applied (DIS-027) |

Index on `(first_pending_at)` for discovery order and for DIS-027.

Written by the trigger `trip_delay_log_marks_pending`
(`AFTER INSERT ON trip_delay_log FOR EACH ROW`), inside 004's transaction:

```text
INSERT (NEW.dated_trip_id, NEW.seq, NEW.created_at)
ON CONFLICT (dated_trip_id) DO UPDATE SET latest_seq = greatest(latest_seq, EXCLUDED.latest_seq)
                                          -- first_pending_at kept
```

Cleared by 005 as the last statement of a trip's transaction, only when it has read up to the mark:
`DELETE ... WHERE dated_trip_id = $1 AND latest_seq <= $cursor`. When that deletes nothing, 005 sets
`first_pending_at` to the `created_at` of the first entry above its cursor. 005 never locks this row
earlier in its transaction.

**Backfill** in `0009`: one row per trip already in `trip_delay_log`, with `max(seq)` and
`min(created_at)`, written by the SQL function `disruption_feed_backfill()` that the migration calls
(`INSERT ... ON CONFLICT DO NOTHING`), so tests call it directly.

**Coupling**: the trigger runs inside 004's telemetry transaction; if it fails, that transaction
fails and is redelivered. Covered by running 004's `live` tests with `0009` applied (quickstart 1).

### `disruption_processing` (one row)

| Column | Type | Notes |
| --- | --- | --- |
| `singleton` | `boolean PRIMARY KEY CHECK (singleton)` | |
| `last_pass_at` | `timestamptz NULL` | end of the last completed worker pass |
| `last_entry_at` | `timestamptz NULL` | when an entry was last applied |

Behind or stopped (DIS-027): `last_pass_at` null, or `now() - last_pass_at` or
`now() - min(disruption_feed_pending.first_pending_at)` above `DISRUPTIONS_LAG_THRESHOLD_SECONDS`.
An empty pending table means nothing is waiting.

### Changes to existing tables (0009)

- Trigger `trip_delay_log_marks_pending` on `trip_delay_log`, above; no column or index of 004's
  table changes.
- `audit_log.subject_kind` `CHECK` widened to add `disruption` (research R8; 013 owner review).

### Disruption states

```text
 automatic:  (crossing) -> active --(delay <= 300 or ended by silence / vehicle_moved_on)--> active + close pending
             active + close pending --(crossing)--> active
             active + close pending --(hold passes)--> closed (hold_end) --(crossing)--> active (same id; new starts_at, ends_at cleared)
             active --(last stop)--> closed (last_stop) --(crossing)--> active (same id; as above)
             active --(operator cancellation or delay on its trip becomes active)--> closed (replaced_by)
 any:        active --(operator edit or extend)--> active, operator_controlled
             active / closed --(operator close)--> closed (operator)
             closed --(operator extend)--> active, operator_controlled
                       (refused, 409 automatic_already_open, while a newer automatic one of the
                        same dated trip is active)
             active --(ends_at reached)--> closed (period_end)
             active / closed --(operator dismiss)--> dismissed  (final; nothing leaves it)
```

After `operator`, `period_end` of a taken-over one, or `replaced_by`, a later crossing creates a new
automatic disruption. After `dismissed`, no automatic disruption opens for that dated trip.

## 0010: network editing

### Changes to 001 tables

| Table | Change |
| --- | --- |
| `lines` | add `in_service boolean NOT NULL DEFAULT true`; passenger queries filter on it (NED-002) |
| `timetables` | add `in_service boolean NOT NULL DEFAULT true`; a retired timetable's trips are not shown to passengers (NED-002); retiring one is refused while in-service trips use it (NED-004) |
| `lines`, `stops`, `route_variants`, `timetables`, `planned_trips` | add `origin text NOT NULL DEFAULT 'snapshot' CHECK (origin IN ('snapshot', 'staff'))` and `version integer NOT NULL DEFAULT 1` (research R12, R5); `version` is bumped by every staff edit and by a snapshot load that changes the row's values, so an edit based on values the load replaced is refused (NED-008) |
| `timetables` | the `UNIQUE (line_id, day_type, kind)` becomes a unique index `WHERE in_service`, so a retired timetable no longer holds its combination (owner decision 2026-11-30) |
| `variant_stops` | `position_relation` becomes nullable: a position entered by staff has no OpenStreetMap relation. A trigger accepts `NULL` only in a variant with `origin = 'staff'` (owner decision 2026-11-30) |
| `audit_log` | `subject_kind` `CHECK` widened to add `line`, `stop`, `variant`, `timetable`, `trip` (research R8) |

Existing rows become `origin = 'snapshot'`, `version = 1`, so the upgrade changes no answer. The
load (`network::load`) retires only absent rows with `origin = 'snapshot'` and refuses a snapshot
that would retire an item an in-service staff item uses (research R12).

### `network_edits` (append-only)

| Column | Type | Notes |
| --- | --- | --- |
| `id` | `bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY` | referenced from the audit entry |
| `occurred_at` | `timestamptz NOT NULL` | |
| `actor_id` | `uuid NOT NULL REFERENCES accounts (id)` | |
| `item_kind` | `text NOT NULL` | `line`, `stop`, `variant`, `timetable`, `trip` |
| `item_id` | `text NOT NULL` | |
| `action` | `text NOT NULL` | `created`, `edited`, `retired` |
| `before`, `after` | `jsonb NULL` | full values, including shapes and stop times (FR-41) |

Same append-only guard as `audit_log`. Written with the audit entry in the edit's transaction
(NED-006).

### Staff source record

A `source_records` row `staff-edits` is created by the first timetable created by staff, in the
same transaction, so timetables created by staff can name it (`timetables.source_record_id NOT
NULL`). `0010` does not create it, because `GET /api/v1/network/sources` lists every source record
and the upgrade must change no answer (owner decision 2026-11-30). The load keeps it while a
timetable refers to it.

### Identifiers

Staff-chosen ids follow `specs/001-network-and-schedules/contracts/identifiers.md` (ASCII letters,
digits, `-` and `.`), are checked for uniqueness across retired items too, and are never reused
(NED-007).
