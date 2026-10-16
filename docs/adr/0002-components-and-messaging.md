# ADR 0002: Components, messaging and frontend

Status: accepted by the team, 2026-10-16. Supersedes the decomposition proposal in ADR 0001.

## Context

Requirements decisions D-01..D-12 (`docs/requirements.md`) add simulated bus telemetry,
a virtual payment provider, QR validators and an auto-renewing pass. The brief requires
synchronous and event-based communication across independently deployed components.

## Decision

- Backend services in Rust (Axum/Tokio, sqlx, async-nats): `core-api`, `notifications`,
  `telemetry-gateway`, `bus-simulator`, `payment-mock`.
- Frontend `passenger-web` (directory `web/`): React + Vite + TypeScript SPA served by nginx, which proxies `/api/*`.
  Admin and validator pages live in the same app behind roles (D-12).
- Events: NATS JetStream. Core domain events go through a transactional outbox;
  telemetry is published directly. Event ids double as `Nats-Msg-Id` for broker dedup,
  and consumers keep an inbox of processed ids.
- Notifications owns subscriptions and the inbox in its own database, so core only
  publishes facts ("disruption changed") and never needs to know who is subscribed.
- One PostgreSQL server with one database per owning service.

## Consequences

- Telemetry volume and notification fan-out never touch the core transaction path.
- Two toolchains in CI (Cargo and npm).
- Outbox relay and inbox tables are needed for exactly-once effects on top of
  at-least-once delivery.
- The teaching staff still need to confirm that NATS + outbox satisfies their expected
  asynchronous boundary (open question).
