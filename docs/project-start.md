# Start with a small distributed slice

## Proposed architecture

Use one repository and Cargo workspace so interface changes, tests, and deployments
can be reviewed together. Keep independently deployable processes for:

| Component | Responsibility | Suggested implementation after bootstrap |
| --- | --- | --- |
| Passenger web | Browse network, buy/use tickets, manage subscriptions | Choose a familiar web framework; Rust SSR is optional |
| Core API | Network, schedules, disruptions, ticket rules, validations, capacity | Axum/Tokio, PostgreSQL, migrations, OpenAPI |
| Notifications | Subscription matching, delivery, retry and delivery history | Separate Rust worker/API with a durable inbox |

These are proposals, not requirements imposed by the brief. Keep the core domain
together initially; splitting ticketing, capacity, and schedules into separate
services adds transaction and operational work before the team has working behavior.
Notifications provide the required independent supporting backend boundary.

The current three-process scaffold establishes packaging and checks only. It has
no API interactions or events and does not yet meet the distributed integration
requirements in the assignment.

Recommended first feature: a passenger browses a seeded line and subscribes to it;
an operator records a disruption; a separate notification worker delivers a
notification visible to that passenger. Test this through the deployed web/API
boundary and with the notification process stopped and restarted.

## Reliable communication

Use synchronous HTTP/JSON for passenger/operator requests. Define OpenAPI contracts
and explicit DTOs. Share schema/contracts if useful, but avoid exposing database
models across application boundaries.

Use asynchronous domain events for notifications. Start with a transactional
outbox in PostgreSQL: a disruption change and its outgoing event commit together.
The independent worker polls/claims outbox entries, processes them, and records
delivery. A broker such as RabbitMQ/NATS can be introduced behind this contract
when there is a clear need. Agree with the teaching staff whether database-backed
outbox delivery demonstrates their intended event-based interoperability.

Use stable event IDs, schema versions, bounded retries, timeouts, and an inbox with
unique event IDs. Target at-least-once delivery plus idempotent consumers. Test
crashes before/after delivery and retries; an external email provider may need an
idempotency key to avoid duplicate delivery after a crash.

Keep ticket validation and capacity changes in a transaction with concurrency
control. Require client operation IDs for retryable purchase/validation requests.
Define the rule for two concurrent validations of a last-use ticket before coding.

## Work order for a five-person team

| Period | Concrete outcome |
| --- | --- |
| Now to October 27 | Requirements IDs, ambiguities, domain model, component boundaries, first ADRs, runnable CI scaffold |
| October 28 to November 17 | First distributed slice, durable events, self-hosted development runner, automatic deployment and deployed acceptance tests |
| November 18 to December 11 | Ticket/capacity concurrency, failure/recovery tests, separate production deployment, observability, evidence analysis, report and demo |

Give each member an initial area: requirements/contracts; core domain/persistence;
passenger UI; notifications/integration; infrastructure/testing/evidence. Rotate
reviews across areas: the brief requires every member to explain the whole system
in the individual defense.

Use focused branches and dependent GitButler stacks. Link each task/PR to a
requirement and test. Record AI evidence as work happens, including rejected
assumptions and corrections, rather than reconstructing it for the final report.

## Decisions to settle next

1. Where will the separate development and production hosts run, and who owns them?
2. Which ticket rules, notification channels, capacity semantics, and operator roles
   will the first release support?
3. Which UI stack does the team already know? Rust is valuable for the services;
   it need not dictate the frontend if learning it would delay the first slice.

For the final system, add PostgreSQL persistence/migrations, API and event contract
tests, full passenger acceptance tests, authentication/authorization, structured
logs, metrics, and a verified production promotion/rollback path. Add coverage,
mutation and load testing where they validate actual risks, especially ticket
invariants and concurrency.

## References for implementation choices

- [Cargo CI guidance](https://doc.rust-lang.org/cargo/guide/continuous-integration.html)
- [Clippy CI guidance](https://doc.rust-lang.org/clippy/continuous_integration/index.html)
- [Axum documentation](https://docs.rs/axum/latest/axum/)
- [PostgreSQL transaction isolation](https://www.postgresql.org/docs/current/transaction-iso.html)
- [GitHub container publishing](https://docs.github.com/en/actions/tutorials/publish-packages/publish-docker-images)
