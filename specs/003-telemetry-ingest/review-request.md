# Review request: 003 telemetry and simulator

**Implementation is available in the local PR stack; named-owner approval is not inferred.** Spec PR:
https://github.com/Lufas360/MetroIsJustABus/pull/51

Read [spec.md](spec.md), [plan.md](plan.md), then the
[HTTP contract](contracts/http-api.md), [delivery contract](contracts/telemetry-delivery.md)
and [data model](data-model.md). Alternatives are in [research.md](research.md).

| Reviewer | Explicit decisions requested |
| --- | --- |
| Simão | 001 schedule/shape consumption, same-instant stop events, sequence/dedup/reorder responsibilities for 004/012, operational retention and legacy-stream migration |
| Miguel | Reuse of 002 auth/cache/errors, matching device identity, Svc access for simulator list/fault controls and resulting access-matrix rows |
| Luís | Simulator-owned durable journal, existing-volume provisioning, coordination/resource limits, retry/fault semantics and integration evidence |

Respond separately for Spec and Plan: approve, approve with changes, or object, with
the reviewed commit/date and affected scope. Approval is not inferred from silence or
a merged dependency. Luís approved retention; the implemented migration and consumer boundary still need
Simão's review before final Plan acceptance. No tracker boxes are ticked here.

Validation is recorded in `docs/evidence/ai-log.csv`: local Rust/static/process tests,
real PostgreSQL/NATS migration checks, Compose authentication and simulator fault/restart/
outage checks. No deployed VM, GitHub Actions success or independent human code review
is inferred from those local checks. Consumer history/occupancy effects remain 004/012 work.
