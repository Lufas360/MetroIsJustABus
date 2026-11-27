# Project start

Requirements and decisions live in [requirements.md](requirements.md); component and
messaging choices in [ADR 0002](adr/0002-components-and-messaging.md).

## Architecture

```text
 bus-simulator ──HTTP──▶ telemetry-gateway ──▶ NATS JetStream ◀── core-api outbox relay
                                                 │       │
                                   telemetry.v1.>│       │core.v1.>
                                                 ▼       ▼
 passenger-web ──/api/core──▶ core-api ◀──────────┘   notifications ◀── web (/api/notifications)
                  │                                      │
                  └──HTTP──▶ payment-mock                └── own database (subscriptions, inbox)
                  └── PostgreSQL `core` database
```

| Component | Port | Responsibility | Requirements |
| --- | --- | --- | --- |
| `passenger-web` (`web/`) | 8082 | React/Vite/TS SPA: passenger, admin and validator pages; nginx proxies `/api/*` | FR-01.3, FR-15, FR-24, FR-28, FR-29, FR-36..39 |
| `core-api` | 8080 | Network, schedules, disruptions, accounts, orders, tickets, validations, occupancy; outbox relay; consumes telemetry | FR-01..05, FR-08, FR-10, FR-14, FR-18..31, FR-36..43 |
| `notifications` | 8081 | Subscriptions, matching core events to subscribers, in-app inbox and real-time delivery | FR-06, FR-07, FR-32..35 |
| `telemetry-gateway` | 8083 | Authenticates buses, validates telemetry, publishes to JetStream with dedup IDs | FR-09, FR-11..13, FR-17 |
| `bus-simulator` | 8084 | Drives simulated buses along route shapes; fault-injection control API | FR-16 |
| `payment-mock` | 8085 | Idempotent virtual charges with test-card outcomes | FR-19..22 |
| PostgreSQL | 5432 | Databases `core` and `notifications` (one per owning service) | NFR-07 |
| NATS JetStream | 4222 | Durable event streams `TELEMETRY` and `CORE` | NFR-09 |

Shared Rust crates: `crates/platform` (Axum bootstrap, health, tracing, DB/NATS
connections) and `crates/contracts` (event envelope, subjects, cross-service DTOs).
A service never reads another service's database.

## Communication

- Synchronous HTTP/JSON for user requests (web -> core/notifications) and for
  payment (core -> payment-mock), always with timeouts and idempotency keys.
- Events through NATS JetStream, wrapped in `contracts::Envelope` (event id, type,
  schema version, timestamp). The event id is sent as `Nats-Msg-Id` so JetStream
  drops duplicates; consumers also keep an inbox of processed ids.
- Core domain events are written to the `outbox` table in the same transaction as
  the change; a relay publishes them. Telemetry is published directly (A-04).
- Services start without their dependencies: `/healthz` is liveness only, `/readyz`
  reports database/NATS reachability. This keeps failure isolation (NFR-10) testable.

## What the scaffold provides

The scaffold gives every component something running to connect to. It does not
implement the domain:

- Thin end-to-end path: simulator -> gateway -> JetStream -> core-api -> web map
  shows live (placeholder-route) buses.
- `core-api`: `GET /api/v1/lines` reads the network tables. All other routes exist
  and return `501` with the requirement ID they belong to.
- `payment-mock`: in-memory idempotent charges with test cards.
- `notifications`: durable consumer of `core.v1.>` that logs events; inbox API stubbed.
- `web`: routes `/`, `/tickets`, `/admin`, `/validator` with the live map on `/`.

## Work split for five people

Each stream owns its directories and opens PRs against the contracts. Every PR,
contract changes (`crates/contracts`, migrations) included, needs one approving review
to merge (team plan H4, agreed on 2026-11-27).

| Stream | Owns | First PRs |
| --- | --- | --- |
| 1. Network & disruptions | `core-api` network/schedule/disruption modules, seed data | Metrobus data source + seed migration (FR-01.1/2); lines/stops/trips API; disruptions CRUD + outbox events (FR-37) |
| 2. Tickets & payments | `core-api` accounts/orders/tickets/validations, `payment-mock` | Auth + roles (FR-42/43); order -> payment -> ticket saga (FR-19..21); signed QR + validation rules (FR-23..27) |
| 3. Telemetry | `bus-simulator`, `telemetry-gateway`, telemetry consumer in core | Real shapes in simulator; stop events + delay calc (FR-10); auto-disruption (FR-14); fault API (FR-16) |
| 4. Web | `web/` | Map with real shapes + live buses (FR-01.3); ticket purchase + QR display; validator scanner; admin pages |
| 5. Notifications & platform | `notifications`, CI/CD, infrastructure, evidence | Subscriptions + inbox + SSE (FR-32..35); dev runner + deploy (Milestone 2); production + monitoring |

Rotate reviews across streams: everyone must explain the whole system in the
individual defense.

## Order of work

| Period | Outcome |
| --- | --- |
| Now to October 27 | Requirements and decisions (done), component decomposition, ADRs, scaffold running in Compose |
| October 28 to November 17 | Self-hosted dev runner, automatic dev deployment, first real slice per stream, contract tests |
| November 18 to December 11 | Concurrency/failure tests, production deployment and strategy, monitoring, evidence analysis, report and demo |

Record AI-assisted work in `docs/evidence/ai-log.csv` as it happens, including
rejected suggestions and corrections.
