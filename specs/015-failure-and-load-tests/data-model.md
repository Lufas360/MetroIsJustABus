# Data Model: Failure and Load Tests

Feature 015 adds no application database tables. The following records exist only
for one test run and its result artifact.

## TestRun

One bounded invocation of the failure suite or load suite.

| Field | Type | Constraints |
| --- | --- | --- |
| `run_id` | UUID | Unique per invocation |
| `revision` | string | Tested source/image revision; explicit value, never guessed |
| `environment` | string | Local isolated Compose or authorized development deployment |
| `started_at`, `finished_at` | UTC timestamp | Wall-clock boundaries |
| `configuration` | object | Concurrency, request mix, bus cadence, warm-up, duration, thresholds, failure matrix |
| `status` | enum | `passed`, `failed`, or `unverified` |
| `checks` | list of CheckResult | One result per scenario/assertion group |

## CheckResult

Outcome of one outage, restart, event-count, or performance assertion.

| Field | Type | Constraints |
| --- | --- | --- |
| `check_id` | string | Stable scenario identifier |
| `status` | enum | `passed`, `failed`, or `unverified` |
| `started_at`, `finished_at` | UTC timestamp | Required if the check ran |
| `expected`, `observed` | object | Structured values sufficient to explain the result |
| `reason` | string or null | Required for failed or unverified checks |

## RequestMeasurement

One passenger API operation during the load measurement window.

| Field | Type | Constraints |
| --- | --- | --- |
| `operation` | enum | `read`, `validation`, or `purchase` |
| `elapsed_ms` | number | Monotonic-clock duration for completed requests |
| `outcome` | enum | `success`, `http_error`, `timeout`, or `transport_error` |
| `request_id` | UUID | Synthetic correlation id; no credentials or personal data |

The report aggregates these samples; it does not persist response bodies, bearer
tokens, payment card values, or QR tokens.

## EventExpectation

Expected durable work tracked across a controlled interruption.

| Field | Type | Constraints |
| --- | --- | --- |
| `event_id` | UUID | Stable identity created before failure injection |
| `producer` | string | Service/process that owns publication |
| `consumer` | string or null | Intended durable consumer, when applicable |
| `expected_effect_count` | integer | Normally one for at-most-once durable effects |
| `observed_effect_count` | integer | Count read after recovery |

## BusSample

Synthetic test-bus report and observed position freshness.

| Field | Type | Constraints |
| --- | --- | --- |
| `vehicle_id` | string | Synthetic registered bus |
| `sequence` | integer | Strictly increasing per vehicle |
| `reported_at` | UTC timestamp | Sent at the configured five-second cadence |
| `observed_at` | UTC timestamp | When the resulting position is read |
| `age_seconds` | number | `observed_at - reported_at`; used for the 10-second limit |

These are test-run structures, not new domain entities or service contracts.
