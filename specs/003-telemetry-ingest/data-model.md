# Simulator-owned data model (draft)

Requirements: TEL-006/007/009, FR-12, FR-16, NFR-03/07.
Database `simulator`; proposed service migration
`services/bus-simulator/migrations/0001_simulator_state.sql` (not created yet).

| Entity | Stored data and constraints |
| --- | --- |
| `vehicles` | `vehicle_id` PK (002 device id), last allocated sequence bigint >= 0, active dated trip/schedule snapshot, progress/last processed instant, simulated onboard count, accumulated delay, current fault and expiry, last acknowledged message |
| `pending_messages` | `(vehicle_id, sequence)` PK/FK, immutable typed payload JSON, recorded UTC timestamp, kind, deterministic event id UNIQUE, attempt/next retry/error class; no key/token |
| `fault_requests` | UUID idempotency key PK, vehicle id, canonical typed request JSON and successful response JSON; no expiry that silently permits key reuse |

Use database transactions and vehicle row locks to serialize progress, sequence,
fault changes and queue insertion. Sequence overflow fails visibly; it never wraps.
Elect one active simulator process per database with a session advisory leadership
lock on one dedicated pool connection, using a fixed namespaced lock key. Losing the
connection stops all engine/delivery workers before further work; a replacement takes
the lock and reloads state. Recheck ownership after awaited external calls; stale
workers may mark only their original message acknowledged, never advance fresh
progress. Row locks serialize controls/progress. Test leadership loss and competing
instances, including in-flight sends; duplicate delivery is handled by stable identity.

Only the simulator accesses these tables. Device credentials remain supplied through
configuration, never stored in payload or public fleet state. Gateway remains stateless
apart from the bounded in-memory auth cache; it has no copy of core's device tables.

## Bootstrap and recovery

Add `CREATE DATABASE simulator` to fresh-volume `deploy/postgres/init.sql` only when
implementing. Existing volumes need an explicit provisioning step in deployment before
service migrations. Proposed step, run against the existing Compose PostgreSQL server:

```sh
docker compose exec -T postgres psql -U metro -d postgres -v ON_ERROR_STOP=1 <<'SQL'
SELECT 'CREATE DATABASE simulator'
WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'simulator')\gexec
SQL
```

Serialize deployment provisioning; concurrent database creation is not covered by this
existence check. Check database ownership before use; fail on a differently owned
database. Never delete/recreate pgdata. The service lazily connects and retries migrations
in background before reporting ready. DB outage must not prevent HTTP liveness startup.
Store pool: at most 10 connections, acquire timeout 3 seconds; SQL/transaction deadline
5 seconds. The single leadership connection counts toward the pool limit, leaving
nine connections for concurrent fleet/control/delivery work. No per-bus advisory-lock
connection is allocated; a 35-bus fleet must not consume 35 persistent connections.

Delivered queue rows may be removed after acknowledged-state commit; keep last acked
payload for duplicate controls. Pending operational messages never expire. Monitor the
10,000/vehicle bound; pause before losing progress/events. Retain pgdata across restart
tests and verify state survives actual container recreation.
