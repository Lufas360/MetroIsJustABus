# Telemetry consumer (004 side of the 003 contract)

The producer contract is 003's
[telemetry delivery](https://github.com/Lufas360/MetroIsJustABus/blob/003-telemetry-retention/specs/003-telemetry-ingest/contracts/telemetry-delivery.md)
(PR #52 with PR #57). This file states how `core-api` meets the "Consumer responsibilities" there. The
message types stay at v1 in `crates/contracts/src/telemetry.rs`, unchanged (ASM-03).

| 003 consumer responsibility | 004 implementation | Test |
| --- | --- | --- |
| Persist processed identity in the same transaction as history; ack after commit | `telemetry_inbox` insert with the effect; `run_consumer` acks after the handler returns | crash between commit and ack: redelivery adds nothing |
| Persist a position watermark per vehicle; restart cannot reset it | `vehicle_live.position_sequence`, guarded update | lower sequence after a new `AppState` on the same database is ignored |
| Staleness from `recorded_at`, unknown when older than 30 s | hub and `/vehicles` compute `stale` from `recorded_at` and the core clock | exactly 30 s live, 30 s + 1 ms unknown |
| Deduplicate stop/status by identity, not by the position watermark | inbox for stop and status only | stop event with a sequence below the watermark is still stored |
| Persist the scheduled UTC time used for delay (FR-44) | `stop_events.scheduled_at`, never updated | reload a snapshot with new times; history unchanged |
| Conflicting payload under a processed identity is an anomaly, never a second effect | hash comparison, `telemetry_anomalies` | same identity, different `stop_id`: one effect, one anomaly |

## Consumers

| Durable | Filter subjects | Deliver policy |
| --- | --- | --- |
| `core-api-positions` | `telemetry.v1.position.>` | `New` (existing) |
| `core-api-operational` | `telemetry.v1.stop.>`, `telemetry.v1.status.>` | `All` |
| `core-api-occupancy` (012) | `telemetry.v1.passenger_count.>` | `All` |

`telemetry.v1.passenger_count.>` is consumed by 012 on its own durable, `core-api-occupancy`; see
[occupancy-consumer.md](../../012-occupancy/contracts/occupancy-consumer.md).

## Handler outcomes

| Situation | Result | Acknowledged |
| --- | --- | --- |
| Effect stored, or duplicate | success | yes |
| Undecodable payload, identity mismatch, conflicting copy | anomaly stored | yes (permanent) |
| Database unavailable or transaction failed | error | no; redelivered after 5 s |

Delivery order is not relied on (research R2).
