# Occupancy consumer (012 side of the 003 contract)

This states how `core-api` meets 003's consumer responsibilities for `passenger_count` messages
([telemetry delivery](https://github.com/Lufas360/MetroIsJustABus/blob/003-telemetry-plan/specs/003-telemetry-ingest/contracts/telemetry-delivery.md),
"Consumer responsibilities"). 003 asks for "012's reviewed rule" for late counts. That rule is
below, under "Late counts". Producer: Luís (003). Consumer: Simão (012).

## Message

The message is `telemetry.v1.passenger_count.{vehicle_id}`, type `telemetry.passenger_count`,
version 1. Its data is `PassengerCount { vehicle_id, trip_id, stop_id, boarded, alighted,
recorded_at, sequence }` (`crates/contracts/src/telemetry.rs`). `boarded` and `alighted` are the
people counted at that stop (deltas), not a running total. 012 does not change the message.

## Consumer

| Durable | Filter | Deliver policy |
| --- | --- | --- |
| `core-api-occupancy` | `telemetry.v1.passenger_count.>` | `All` |

The consumer is separate from 004's `core-api-positions` and `core-api-operational`. A failure here
never holds back positions, stop events or status (OCC-017). `All` processes every count still
retained in the stream once, including those produced before 012 was deployed (ASM-05).

## Handler outcomes

| Situation | Result | Acknowledged |
| --- | --- | --- |
| Count stored (matched or unmatched), or duplicate of a stored identity | success | yes |
| Undecodable payload, identity mismatch, conflicting copy (same identity, other content, any kind) | anomaly in `telemetry_anomalies` | yes (permanent) |
| Database unavailable or transaction failed | error | no; redelivered after 5 s |

The identity `(vehicle_id, sequence)` and event id `UUIDv5(vehicle_id:sequence)` are checked as 004
checks them. The identity is recorded in `telemetry_inbox` (kind `passenger_count`) in the same
transaction as the count and its effect, and the message is acknowledged after commit.

## Late counts (the rule 003 asks for)

- Counts are **never** filtered by the position watermark or by any lower-sequence rule. Every
  count with a new identity enters history once.
- The occupancy of a bus on a trip is the sum of its counts, so it does not depend on arrival order.
- The count after each stop and its anomaly flag follow the **recorded order**: `recorded_at`, then
  `sequence`. A late count takes its recorded place, and the later values of that trip and bus are
  recomputed.
- The capacity of a bus on a trip is the one in effect at the `recorded_at` of its earliest count
  on the trip (OCC-012). A late count that is earlier than every stored one changes it.
- A late count for a trip that already ended is stored and updates that trip's values. It does not
  make the trip active again; activity follows 004 (LIV-019), and counts take no part in it.

## What the producer can rely on

- No count is lost or applied twice across a core restart or a consumer outage. This holds while
  the stream retains it (PR #57).
- A count is used only as a door-sensor count. No ticketing state reads or writes it (FR-30).
- Counts that cannot be matched (unknown trip, other timetable, retired trip, no service that day,
  stop not on the trip) are stored as unmatched and never become occupancy.
