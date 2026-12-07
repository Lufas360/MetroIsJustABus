# HTTP contract draft v1

Requirements: FR-09, FR-16, FR-17, FR-43, NFR-03. No route here is implemented
by this documentation. Errors use existing `ApiError` with `error` and `message`.

## Gateway

`POST /api/v1/telemetry`: `Dv(bus)`, `X-Device-Key`. Body is existing
`contracts::telemetry::TelemetryMessage`. Shared auth rejects dual credentials (422),
missing/invalid/revoked/disabled credentials (401 `unauthenticated`), and valid accounts
or wrong device types (403 `forbidden`). Device id must match `vehicle_id` (403).
Never trust `DEVICE_KEYS` in gateway after adoption.

Reuse `SignatureResolver::with_device_verifier` and shared route guards. Invalid JSON
and validation errors return 422 `invalid_telemetry`, with no publish. Maximum body
is 64 KiB (413 for excess). Vehicle id must satisfy 002's registered-device format;
trip/stop ids follow 001's identifiers. Sequence is 1..i64::MAX so PostgreSQL and
Rust agree. Coordinates must be finite and in geographical range. `recorded_at`
must be at most 60 seconds ahead of gateway UTC now; old operational events remain
valid for recovery. No age cutoff silently discards them. Trip/stop references are
validated downstream; gateway does not synchronously query schedules.

`202` empty body only after broker acknowledgement, including an acknowledged broker
duplicate. Broker error/timeout returns `503 broker_unavailable`; retry original
message. Verification is bounded to two seconds; broker publish to two seconds.
Client timeout is five seconds, covering both stages. An HTTP failure may follow a
successful broker write: the caller must reuse the message identity.

Gateway does not promise to detect conflicting payloads under one identity: broker
dedup may hide a conflict during its window. Producers must never reuse identity;
consumers compare persisted identity/payload and record conflicts they receive.

## Simulator

Proposed 002 access-matrix decisions: both routes below are `Svc`, using
`X-Service-Token: <AUTH_SERVICE_TOKEN>` through shared auth. Not proxied by web nginx.
No passenger/admin UI is added. Health is public. Missing/invalid service token is
401; secrets and device keys never appear in fleet responses.

`GET /api/v1/vehicles`: 200 array ordered by vehicle id. Each item has `vehicle_id`,
`state` (`idle`, `running`, `offline`, `breakdown`, `unavailable`), nullable `trip_id`,
nullable `lat`/`lon`, nullable `recorded_at`, `last_send_ok`, `pending_count`,
`timetable_kind` (nullable), and nullable `fault` with `id`, `kind`, `expires_at`.
Only loaded/observed coordinates are returned. No synthetic zero location.

`POST /api/v1/vehicles/{id}/faults`: requires UUID `Idempotency-Key`. Body denies
unknown fields and is one of:

```json
{"kind":"delay","duration_seconds":60}
{"kind":"breakdown","duration_seconds":60}
{"kind":"offline","duration_seconds":60}
{"kind":"duplicate"}
{"kind":"reset"}
```

Duration is integer 1..3600. One active timed fault per vehicle. Delay holds movement
and adds duration to remaining stop times; breakdown holds movement, emits breakdown
status and resumes with accumulated delay; offline suppresses delivery while movement
continues and journals operational events (intermediate positions may be coalesced).
Expired faults clear on restart as well as during normal operation. Reset ends the
current fault without rewinding position, sequence or accumulated delay.

Duplicate enqueues one replay of the latest acknowledged message, with exactly the
original payload and sequence. It requires such a message (409 `no_message_to_duplicate`).
It allocates no new sequence and publishes no synthetic status event.

200 body: `fault_id` (the UUID key), `vehicle_id`, `kind`, nullable `expires_at`.
Exact replay returns the stored response even after expiry/reset. Same key with
different vehicle/body returns 409 `idempotency_conflict`. A new timed fault while
another is active returns 409 `fault_active`; use reset first. Unknown vehicle is
404 `not_found`, malformed key/body is 422 `invalid_request`, unavailable simulator
store is 503 `storage_unavailable`. Apply fault and save successful idempotency result
in one transaction; rejected requests change nothing. Concurrent controls serialize
per vehicle. Lookup of an existing key precedes active-fault checks.

## Startup, readiness and configuration

All services start HTTP without upstream dependencies. `/healthz` is public liveness;
`/readyz` is public 200 when required local initialization and dependencies are usable,
503 otherwise. A negative readiness check never stops retries or rejects a request
that can safely use the 002 auth cache.

Gateway readiness requires stream initialization and broker reachability; do not make
core availability a hard readiness condition when warm-cache ingest is allowed.
Simulator readiness requires migrated writable store and a successful schedule refresh.
Gateway outage is visible in fleet delivery state and backlog; it does not make the
simulator's control API unready. Never hang health handlers on an unbounded probe.

| Setting | Proposed default / use |
| --- | --- |
| `CORE_API_URL` | host `http://127.0.0.1:8080`, Compose `http://core-api:8080` |
| `AUTH_SERVICE_TOKEN` | reuse 002 shared internal token; required for controls/verification |
| `AUTH_SESSION_SECRET` | reuse 002 shared auth layer for credential classification |
| `GATEWAY_URL` | host `http://127.0.0.1:8083`, Compose `http://telemetry-gateway:8080` |
| `DATABASE_URL` (simulator) | own `simulator` DB on existing PostgreSQL |
| `DEVICE_KEYS` (simulator only) | existing bus-id/key fixtures; never returned or logged |
| Position cadence | fixed normal five seconds; injected clock for tests |

Keep loopback host bindings. No `depends_on` condition may prevent an outage-startup
test. Production defaults/seed guards must match 002; do not invent a new public token.
