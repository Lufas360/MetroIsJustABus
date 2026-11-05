# ADR 0001: Workspace with independent notification boundary

Status: proposed for team review, 2026-10-06.

The brief requires a distributed system with a core backend, passenger web app,
and independently deployed notification capability, plus synchronous/asynchronous
communication. A five-person team must deliver by December 11.

Propose one repository, a Cargo workspace for Rust services, a core backend owning
the initial transactional domain, and a notification process with a durable event
interface. Keep the passenger app separately deployable. Use Compose initially.

Benefits: cross-component changes and tests stay together; service boundaries remain
real; notification failures can be isolated. Costs: shared repo/CI coordination,
explicit contract versioning, outbox/inbox design and delivery correctness.

The scaffold (Axum services, health probes, a thin telemetry path and `501` stubs) does
not yet implement these domain boundaries or the outbox/inbox event communication. Revisit decomposition when concrete concurrency/scaling requirements
justify a split, and choose the final UI and infrastructure with the team.
