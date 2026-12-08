# Test Run Report Contract

The runners emit one JSON summary per invocation. It is an evidence artifact, not a
product API. A report contains only synthetic identifiers and must not include
credentials, tokens, card numbers, QR payloads, or passenger data.

## Required fields

| Field | Type | Meaning |
| --- | --- | --- |
| `schema_version` | integer | Report format version; starts at 1 |
| `run_id` | UUID | Unique run identifier |
| `suite` | string | `failure-recovery` or `load` |
| `revision` | string | Explicit tested revision/image tag |
| `environment` | string | `local-compose` or `development` |
| `started_at`, `finished_at` | UTC timestamp | Run boundaries |
| `configuration` | object | Actual workload/failure settings |
| `status` | string | `passed`, `failed`, or `unverified` |
| `checks` | array | Individual scenario outcomes |
| `summary` | object | Counts and measurements described below |

Each check contains `check_id`, `status`, `expected`, `observed`, and `reason`
(null only for a pass). Load summaries include per-operation attempted, successful,
and failed counts; p50/p95/p99 latency in milliseconds; the configured p95 limit;
bus count and cadence; maximum observed position age; and the observed failure
percentage. Failure summaries include each component, restart time, time to
functional recovery, expected event/effect count, observed count, and duplicate
effect count.

## Status rules

- `failed` if an executed assertion fails, an operation error rate exceeds 1%, a
  latency/freshness threshold is missed, a durable effect is missing/duplicated,
  or functional recovery exceeds 60 seconds.
- `unverified` if the intended workload/matrix cannot run, any required operation
  has fewer than 1,000 successful samples, the tested revision is unknown, or an
  environment limitation prevents a required check.
- `passed` only when every required check ran and passed. A failed result takes
  precedence over unverified checks in the overall status.

Exit codes match existing E2E scripts: 0 passed, 1 failed, 2 unverified with no
failure.
