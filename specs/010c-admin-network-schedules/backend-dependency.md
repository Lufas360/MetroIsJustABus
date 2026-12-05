# Backend Dependency: Staff network discovery

**Status**: First-release producer dependency. Implemented under owner authorization on 2026-12-05. Independent review pending. [Handoff](handoff.md).

## Scope and ownership

One core-api owner owns this slice, proposed branch `010c-staff-network-search` from current `develop`. The producer owns the staff search handler/query module and its explicit response projections, the five collection GETs in `services/core-api/src/access.rs`, corresponding access matrix updates and producer tests. Review with the 001/005 network and 002 access owners. Keep existing edit semantics, public consultation, storage ownership, events and deployment boundaries. Prefer existing schema, readiness and error helpers. Add measured query/index changes only when evidence warrants and separately review any migration.

## Dependency tasks

- [x] B001 Reconcile US1/F1 and the v1 contract against the current base and use its fixtures on both sides. Record owner authorization and pending independent review.
- [x] B002 Add proposed DTO and PostgreSQL search logic to the scoped core/contract modules. Use bound input, resource-specific projections, deterministic ordering, bounded pagination and a consistent view within each page. Verify literal wildcard handling, stored-record coverage, same-kind and same-filter cursor constraints, limit caps and empty success. Review query plan for representative network sizes before proposing index work.
- [x] B003 Register all five protected GETs centrally beside 005 mutations, preserve the current route table behavior and adapt its tests. Test operator and admin success, unauthenticated/expired 401, passenger/bus/validator 403, denied request with invalid query, readiness and database failure. Verify GETs introduce no edit, audit entry or event and leave public routes unchanged. Proposed target `services/core-api/tests/network_staff_search.rs` plus existing access/contract suites.
- [ ] B004 Run the producer verification in [quickstart.md](quickstart.md) in disposable PostgreSQL and Compose. Supply real peer-review status and evidence to the integration owner. Submit an independently reviewable dependency for integration before 010c's real-route acceptance.

## Parallel work and join point

The 010c web module uses the documented contract fixtures and injected authenticated transport. The producer owner implements and tests on a separate focused branch. The shell owner forward-ports #59 on a separate branch using the [integration sequence](handoff.md). The web branch does not write Rust, route registration or repository-global tests. The two dependency branches remain independent of one another. When both prerequisite changes are in the integration base, update 010c per the repo workflow, register its page through the integration owner, and run browser-to-core acceptance with the real routes. Passing fixture tests alone leaves first-release acceptance open.
