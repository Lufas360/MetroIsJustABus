# Delay feed for 005 (internal to `core-api`)

Requirement: LIV-014 (FR-14 input). Consumer: feature 005 (automatic disruptions). Producer: 004.
Both are modules of `core-api` sharing the `core` database; this is not a network interface, but it is
a contract between two features and changes need both owners' agreement.

## Table `trip_delay_log`

Columns are in [data-model.md](../data-model.md#trip_delay_log--feed-for-005-append-only-liv-014).

| `change` | Meaning | Fields |
| --- | --- | --- |
| `trip_activated` | trip became active: first time, after `silence`, or after `vehicle_moved_on` when a replacement bus names it | `delay_seconds` = current delay (may be null) |
| `delay_changed` | current delay changed | `delay_seconds` = new signed value; `cause_event_id` = stop event |
| `trip_ended` | trip stopped being active | `ended_reason`; `delay_seconds` = last known delay |

## Guarantees

1. An entry is committed in the same transaction as the change it describes. If the change is rolled
   back, so is the entry.
2. Redelivered or concurrent copies of a telemetry message add no entry (inbox, research R3). Each real
   change appears exactly once (SC-006).
3. Entries are only written when the value or state actually changes: a stop event that leaves the
   current delay unchanged adds nothing.
4. **Per dated trip, `seq` order equals commit order.** Every transaction that writes an entry for a
   trip holds that trip's `live_trips` row lock before inserting into the log and keeps it until
   commit, so a later transaction on the same trip draws a higher `seq` and commits after
   ([data-model.md](../data-model.md#trip_delay_log--feed-for-005-append-only-liv-014)).
   **Across trips there is no such order**: transaction A can draw `seq` 10 for trip X and stay open
   while transaction B draws 11 for trip Y and commits; a reader that keeps one global cursor moves
   to 11 and never sees 10 when A commits. No waiting time makes a global cursor safe, because no
   maximum commit delay exists. Gaps also occur (rolled-back transactions).
   **005 must keep one cursor per dated trip** and read each trip with
   `live::store::delay_log_after(conn, dated_trip_id, cursor, limit)`, which returns that trip's
   entries with `seq > cursor` in `seq` order. This is safe because, per trip, `seq` follows commit
   order. An index on `(dated_trip_id, seq)` serves these reads.
5. Rows are never updated or deleted.
6. Each insert into `trip_delay_log` also marks its dated trip pending for 005, in the same
   transaction (005 migration `0009`, trigger `trip_delay_log_marks_pending` on
   `disruption_feed_pending`). If the trigger fails, 004's telemetry transaction fails and its
   message is redelivered (005 research R2). Added by 005.

## After a core outage

While core is down, telemetry waits in the stream. On restart the silence sweeper (research R5) can
run before the backlog is processed, so a trip whose last processed telemetry is older than 30 minutes
logs `trip_ended` with `silence`; when the backlog reaches messages of that trip recorded within the
last 30 minutes, it logs `trip_activated` again. Trips that started and ended during the outage can
log `trip_activated` and `trip_ended` with old causes, and a trip that reached its last stop during
the outage may end with `silence` instead of `last_stop`. 005 must tolerate these sequences, for
example by not notifying again for a disruption it already announced. Each entry is still exactly once.

## Replacement bus

The same `trip_ended` then `trip_activated` pair also occurs without an outage. Bus A breaks down on a
dated trip and bus B takes over; both may name the trip. If A, while it is the trip's current
vehicle, reports no trip or another trip, the trip logs `trip_ended` with `vehicle_moved_on`; B's next
message logs `trip_activated`. The current delay is kept across the pair (it comes from stop events, not
from the vehicle).

## What 004 does not do

004 creates, closes and changes no disruption and publishes no disruption event (spec Q1, revised).
The open and close rule agreed by the owner is input for 005's spec (spec ASM-12).
