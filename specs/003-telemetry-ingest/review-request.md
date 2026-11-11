# Review request: 003 telemetry and simulator

**Draft. No owner approval or implementation claimed.** Spec PR:
https://github.com/Lufas360/MetroIsJustABus/pull/51

Read [spec.md](spec.md), [plan.md](plan.md), then the
[HTTP contract](contracts/http-api.md), [delivery contract](contracts/telemetry-delivery.md)
and [data model](data-model.md). Alternatives are in [research.md](research.md).

| Reviewer | Explicit decisions requested |
| --- | --- |
| Simão | 001 schedule/shape consumption, same-instant stop events, sequence/dedup/reorder responsibilities for 004/012, operational retention and legacy-stream migration |
| Miguel | Reuse of 002 auth/cache/errors, matching device identity, Svc access for simulator list/fault controls and resulting access-matrix rows |
| Luís | Simulator-owned durable journal, existing-volume provisioning, leadership/resource limits, retry/fault semantics and integration evidence |

Respond separately for Spec and Plan: approve, approve with changes, or object, with
the reviewed commit/date and affected scope. Approval is not inferred from silence or
a merged dependency. The retention/migration decision in R4 remains open and must be
closed with Simão before final Plan acceptance. No tracker boxes are ticked here.

Validation so far: repository source/contract inspection and Markdown link checks only.
The code paths, new DB schema and scenarios described here have not been implemented,
compiled, exercised in Compose or deployed. Passing CI on docs does not prove them.
