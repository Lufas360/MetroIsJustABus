# Simulator-owned data model (draft)

Requirements: TEL-006/007/009, FR-12, FR-16, NFR-03/07.
Database `simulator`; implemented service migration:
`services/bus-simulator/migrations/0001_simulator_state.sql`. Vehicle progress is an
owned JSON snapshot; pending rows and fault idempotency records are separate tables.

| Entity | Stored data and constraints |
| --- | --- |
| `simulator_vehicles` | `vehicle_id` PK (002 device id), last allocated sequence bigint >= 0, active dated trip/schedule snapshot, progress/last processed instant, simulated onboard count, accumulated delay, current fault and expiry, last acknowledged message |
| `simulator_pending` | `(vehicle_id, sequence)` PK/FK, immutable typed payload JSON, recorded UTC timestamp, kind, deterministic event id UNIQUE, attempt/next retry/claim expiry; no key/token |
| `simulator_fault_requests` | UUID idempotency key PK, vehicle id, canonical typed request JSON and successful response JSON; no expiry that silently permits key reuse |

Use database transactions and vehicle row locks to serialize progress, sequence,
fault changes and queue insertion. Sequence overflow fails visibly; it never wraps.
Each tick locks the vehicle row and compares its persisted five-second UTC bucket.
Two processes cannot generate the same vehicle progress twice in a bucket. Delivery
claims lock the oldest queued message for ten seconds; expired claims may replay the
original identity. A stale failure cannot overwrite an already committed success.

At process initialization, the counter is raised to the greater of its stored value
and current UTC epoch milliseconds. This moves the durable producer above the legacy
in-memory simulator's counter range without resetting pending messages. Clock rollback
cannot lower a persisted counter. State loss/restoration outside this journal still
requires operator recovery or a new device identity; do not silently reset a bus.

Only the simulator accesses these tables. Device credentials remain supplied through
configuration, never stored in payload or public fleet state. Gateway remains stateless
apart from the bounded in-memory auth cache; it has no copy of core's device tables.

## Bootstrap and recovery

Fresh-volume `deploy/postgres/init.sql` creates the simulator database. Existing volumes need an explicit provisioning step in deployment before
service migrations. Implemented provisioning:

```sh
docker compose up -d --wait postgres
bash scripts/provision-databases.sh
```

`deploy/postgres/provision.sql` serializes provisioning with a session lock, refuses
an unexpected owner and creates only missing databases. Repeated provisioning preserves
existing rows; an isolated PostgreSQL E2E test verifies both behaviors.

Serialize deployment provisioning; concurrent database creation is not covered by this
existence check. Check database ownership before use; fail on a differently owned
database. Never delete/recreate pgdata. The service lazily connects and retries migrations
in background before reporting ready. DB outage must not prevent HTTP liveness startup.
Store pool: at most 10 connections, acquire timeout 3 seconds; SQL/transaction deadline
5 seconds. No persistent leadership or per-bus advisory connection is allocated; transaction
row locks and claims provide coordination. A 35-bus fleet does not require 35
persistent database connections.

Delivered queue rows may be removed after acknowledged-state commit; keep last acked
payload for duplicate controls. Pending operational messages never expire. Monitor the
10,000/vehicle bound; pause before losing progress/events. Retain pgdata across restart
tests and verify state survives actual container recreation.
