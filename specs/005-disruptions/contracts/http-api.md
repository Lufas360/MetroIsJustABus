# Disruptions HTTP API (core-api, version 1)

Requirements: FR-02, FR-14, FR-37, FR-43; DIS-008 to DIS-027. Errors use the existing `ApiError`
body (`error`, `message`). Times are RFC 3339: `*_at` in UTC, `*_local` with the Europe/Lisbon
offset (NFR-11), as in the 001 contract. Adding optional fields is compatible; removing or renaming
a field is a breaking change.

## Access (002 access matrix rows)

| Method and path | Access | Matrix |
| --- | --- | --- |
| `GET /api/v1/disruptions` | P | existing row (scaffold `501` today) |
| `GET /api/v1/admin/disruptions` | Op | existing row |
| `POST /api/v1/admin/disruptions` | Op | existing row |
| `GET /api/v1/admin/disruptions/{id}` | Op | **new**, needs Miguel's review |
| `PUT /api/v1/admin/disruptions/{id}` | Op | **new** |
| `POST /api/v1/admin/disruptions/{id}/close` | Op | **new** |
| `POST /api/v1/admin/disruptions/{id}/dismiss` | Op | **new** |

A missing or invalid session is `401 unauthenticated`; a passenger or device credential on an `Op`
route is `403 forbidden` (002 rules 1 and 3). Nothing changes on a refused call (SC-006).

## Bodies

```text
Scope            { kind: "line"|"stop"|"trip", id }          # trip: planned trip id (DIS-017)

Disruption       { id, kind: "delay"|"cancellation"|"diversion"|"other",
                   status: "active"|"closed"|"dismissed",
                   origin: "automatic"|"operator", source: "telemetry"|"operator",
                   scopes: [Scope], description,
                   starts_at, starts_local, ends_at|null, ends_local|null,
                   dated_trip_id|null }

DisruptionList   { items: [Disruption], next_cursor|null,
                   automatic_may_be_out_of_date: bool }      # DIS-027

StaffDisruption  Disruption + { version, operator_controlled,
                   delay_seconds|null, close_pending_since|null, close_cause|null,
                   replaced_by|null, created_at, updated_at }

StaffList        { items: [StaffDisruption], next_cursor|null,
                   processing: { may_be_out_of_date, last_pass_at|null,
                                 last_entry_at|null, oldest_pending_at|null } }

StaffDetail      StaffDisruption + { history: [Change] }
Change           { occurred_at, cause: "operator"|"delay_feed"|"hold_end"|"period_start"
                   |"period_end"|"replaced_by", actor_id|null, before|null, after|null,
                   published: bool }

DisruptionInput  { kind, scopes: [Scope] (1..20), description (1..500 chars),
                   starts_at, ends_at|null }
EditInput        DisruptionInput + { expected_version, status?: "active" }
```

- `description` is plain text and returned as given; clients render it as text, never markup
  (DIS-025). For automatic disruptions it is the fixed English text
  `Trip delayed by more than 5 minutes.` (ASM-07); 009 words it from the fields.
- `dated_trip_id` is `{planned_trip_id}@{service_date}` (001 NET-021) for an automatic
  disruption, and `null` for an operator one. It names the one instance of the planned trip the
  disruption belongs to, so two instances of one planned trip are told apart, and the service date
  of a trip past midnight is known even when the disruption opened on the next calendar date. The
  `trip` scope keeps the planned trip id, which subscriptions use (DIS-017). Additive; added after
  André's review of #90 (2026-11-30).
- The passenger `Disruption` never carries a delay figure (DIS-020). Staff see `delay_seconds`, the
  latest delay the worker applied, labelled as such; live tracking (004) has the current one.

## `GET /api/v1/disruptions` (P)

Query: at most one of `line`, `stop`, `trip`; `limit` (1..100, default 50); `cursor`.

- Returns `active` disruptions whose `ends_at` is null or in the future, including upcoming ones,
  except automatic disruptions that have never been published (research R3, R9); staff routes list
  them;
  newest `starts_at` first; each disruption at most once (DIS-019).
- Filters are widened over the in-service network (research R9): `stop` includes the lines with an
  in-service variant through it and the in-service planned trips calling at it; `line` includes its
  stops and trips; `trip` includes its line and its stops.
- `automatic_may_be_out_of_date` is `true` while automatic processing is behind or stopped
  (DIS-027); the list still contains what is stored.
- **A filtered list is a list of candidates** (André's review of #90, 2026-11-30). The filter
  widens over the network, not over one trip: `line=L` lists disruptions on any stop of any
  in-service variant of L, so a disruption on a stop one variant skips is still listed for L.
  `trip=P` narrows the stops to P's own, but neither filter checks the period against a trip's
  times nor the instance of a planned trip. 009 decides whether a candidate applies to the trip it
  shows (planned trip P of line L, service date D, with its stop times) by its scopes and period:
  - a `trip` scope P applies to P; when `dated_trip_id` is not null, only to the instance `P@D` it
    names;
  - a `line` scope L applies to every trip of L, whatever its variant;
  - a `stop` scope S applies only if the trip calls at S, and only when the trip's time at S
    (`arrival_at`, or `expected_at` when the arrival is unknown) falls in the period;
  - for `trip` and `line` scopes, the period must overlap the trip's run, from its first stop's
    `expected_at` to its last stop's `arrival_at` (or `expected_at`);
  - the period is `starts_at` to `ends_at`, and a null `ends_at` has no end.

| Status | `error` | When |
| --- | --- | --- |
| `400` | `invalid_query` | more than one filter, unknown parameter, bad `limit` or `cursor` |
| `404` | `not_found` | the line, stop or trip does not exist or is out of service |
| `503` | `database_unavailable` | the data store cannot be reached; never an empty list (DIS-024) |

## `GET /api/v1/admin/disruptions` (Op)

Query: `status`, `origin`, `source`, `scope_kind` with `scope_id` (exact), `from`, `to` (period
overlaps), `limit`, `cursor`. Returns `StaffList`, all statuses (FR-37 "view automatically created
ones", DIS-021). Errors as above.

## `GET /api/v1/admin/disruptions/{id}` (Op)

Returns `StaffDetail` with the full history. `404 not_found` for an unknown id.

## `POST /api/v1/admin/disruptions` (Op)

Header `Idempotency-Key: <uuid>` (required). Body `DisruptionInput`. Creates an operator disruption,
`origin = operator`, `source = operator`, status `active`; writes the audit entry
(`disruption_created`) and enqueues one `DisruptionChanged` in the same transaction (DIS-014,
DIS-015). If it is a cancellation or delay on a trip and has started, active automatic disruptions
of that planned trip not taken over close in the same transaction (DIS-028).

| Status | `error` | When |
| --- | --- | --- |
| `201` | | created; body `StaffDisruption` |
| `200` | | same key and same body as an earlier create: the stored disruption, nothing written |
| `400` | `invalid_request` | missing or malformed `Idempotency-Key` |
| `409` | `idempotency_conflict` | same key, different body |
| `422` | `invalid_request` | a scope names an unknown or retired item; `ends_at <= starts_at`; empty or too long description; 0 or more than 20 scopes |
| `503` | `database_unavailable` | |

## `PUT /api/v1/admin/disruptions/{id}` (Op)

Body `EditInput`. Replaces the editable values. Extending is an edit: moving or removing `ends_at`,
or reactivating a closed disruption with `"status": "active"` (DIS-009). On an automatic disruption
it sets `operator_controlled` and `source = operator` and clears `close_pending_since` (DIS-010).
Audit kind `disruption_edited`; one event.

| Status | `error` | When |
| --- | --- | --- |
| `200` | | applied, or values equal to the stored ones (nothing written, research R5) |
| `404` | `not_found` | unknown id |
| `409` | `version_conflict` | `expected_version` is not the stored version; body carries the current `StaffDisruption` |
| `409` | `dismissed_is_final` | the disruption is dismissed (DIS-009) |
| `409` | `automatic_already_open` | reactivating a closed automatic disruption while a newer automatic disruption of the same dated trip is active; body `{ error, message, newer_id }` (DIS-009) |
| `422` | `invalid_request` | as for create |
| `503` | `database_unavailable` | |

## `POST /api/v1/admin/disruptions/{id}/close` and `/dismiss` (Op)

Body `{ expected_version }`. Close sets `closed` with cause `operator`; dismiss sets `dismissed`
(final). Both set `operator_controlled`, write the audit entry (`disruption_closed`,
`disruption_dismissed`) and enqueue one event, none for an automatic disruption never published
(DIS-007). Closing a closed disruption, or dismissing a dismissed
one, answers `200` with nothing written. Any other call on a dismissed disruption is
`409 dismissed_is_final`. Other errors as for `PUT`.
