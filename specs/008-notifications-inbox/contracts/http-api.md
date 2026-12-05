# Notifications HTTP API v1

**Status**: Draft for review; routes align with the existing notifications scaffold.
**Producer**: `notifications` | **Consumer**: passenger web (009c)
**Requirements**: FR-06, FR-07, FR-32..35, FR-43, NFR-02, NFR-03

All passenger endpoints require `Authorization: Bearer <session>` and accept only the
`passenger` role. The account id is taken from the verified 002 session's `sub` claim. Never
accept an account id from the body or query string. Errors use the shared
`ApiError { error, message }` shape.

Canonical paths are the existing scaffold paths; `/inbox` is not introduced. Nginx already
routes `/api/v1/notifications*` and `/api/v1/subscriptions*`, disables buffering for SSE, and
sets a long stream read timeout.

## Access Matrix

| Method and path | Access | Behavior |
| --- | --- | --- |
| `GET /api/v1/subscriptions` | Pa | List caller's subscriptions |
| `POST /api/v1/subscriptions` | Pa | Create or return the caller's existing subscription |
| `DELETE /api/v1/subscriptions/{id}` | Pa | Delete caller's subscription; idempotent |
| `GET /api/v1/notifications` | Pa | List caller's persisted inbox, optionally after `since` |
| `POST /api/v1/notifications/{id}/read` | Pa | Mark caller's notification read; idempotent |
| `GET /api/v1/notifications/stream` | Pa | Best-effort SSE of newly committed notifications until bearer-session expiry |
| `GET /healthz`, `GET /readyz` | P | Liveness/readiness only |

## Subscriptions

### `GET /api/v1/subscriptions`

Returns `200 OK` with the caller's subscriptions ordered by `(created_at, id)`:

```json
[
  {
    "id": "1458c72a-2d97-42cc-9047-77d3ea2d85e8",
    "target_kind": "line",
    "target_id": "U1",
    "created_at": "2026-11-17T15:00:00Z"
  }
]
```

### `POST /api/v1/subscriptions`

Request:

```json
{ "target_kind": "line", "target_id": "U1" }
```

`target_kind` is exactly `line`, `stop` (station), or `trip`. `target_id` is an opaque
identifier under the 001 contract and is compared exactly. The request has no account id.

- New subscription: `201 Created` with the subscription resource.
- Same account/kind/id already exists: `200 OK` with the existing resource (feature-level extra decision,
  not in the shared decision log).
- Invalid kind or malformed body: `422 invalid_request`.

The unique database constraint arbitrates concurrent duplicate requests. A retry after an
uncertain response must not create a second row.

### `DELETE /api/v1/subscriptions/{id}`

Deletes only a subscription owned by the caller. Returns `204 No Content` whether that
subscription existed, was already absent, or belongs to another passenger; non-owned data is
not deleted or exposed.

## Inbox

### `GET /api/v1/notifications`

Returns persisted inbox items owned by the caller. Optional query parameters:

| Parameter | Meaning |
| --- | --- |
| `since` | Opaque exclusive cursor returned by the service; return items strictly after it |
| `limit` | Page size; default 50, maximum 100 |

Items are ordered by the account's commit-safe `delivery_sequence ASC`. `created_at` is display
metadata only and is not used for cursor order. `next_since` is the opaque, account-bound cursor
for the last item in the page, or `null` when the page is empty. The cursor represents the
per-account sequence and is exclusive: only rows with a greater sequence are returned.

```json
{
  "items": [
    {
      "id": "dd57eeaf-5561-4313-8785-1b4a1db13728",
      "title": "Service disruption",
      "body": "A disruption affects U1.",
      "created_at": "2026-11-17T15:00:00Z",
      "read_at": null
    }
  ],
  "next_since": "eyJhY2NvdW50X2lkIjoiLi4uIiwic2VxdWVuY2UiOjF9"
}
```

The cursor is opaque and must bind the authenticated account id and sequence. A malformed cursor
or a cursor bound to another account returns `400 invalid_cursor`. The database assigns
`delivery_sequence` from a per-account counter row locked and incremented in the same transaction
as the notification insert; the lock is held through commit or rollback. This makes sequence
order follow visibility/commit order for that account. Do not use PostgreSQL `now()`, transaction
start time, a timestamp assigned just before commit, or an unlocked sequence allocator as the
cursor order.

The client keeps a separate, durable recovery checkpoint scoped to the signed-in account (the
last cursor of a fully consumed non-empty HTTP page); it must not replace this checkpoint with
an SSE `id`. Discard or switch checkpoints when the signed-in account changes. For gap-free
startup/reconnect it must:

1. Open the authenticated stream and wait for its `: ready` comment, which means the server has
   registered the live listener.
2. Paginate `GET /api/v1/notifications?since=<recovery-checkpoint>` until an empty page.
3. Merge every page with live SSE items, deduplicating by `notification.id`. On each non-empty
   page, persist its `next_since` only after all items in that page have been consumed. On an
   empty page, keep the checkpoint unchanged even though `next_since` is `null`.

The live listener is open before the first page, so rows committed during catch-up are either
observed over SSE or returned by the persisted pages; receiving the same row by both paths is
expected and deduplicated by `notification.id`. Serialize catch-up loops; an SSE event received
while a loop is paging is merged immediately and may trigger/coalesce another catch-up from the
recovery checkpoint. The SSE server does not replay stored frames or promise `Last-Event-ID`
replay.

### `POST /api/v1/notifications/{id}/read`

Sets `read_at` if it is null and returns the notification resource with its persisted timestamp.
Repeating the request returns the same read timestamp. The operation affects only the caller's
notification. Unknown or non-owned ids return the same `404 not_found` response to avoid
disclosing another passenger's inbox.

### `GET /api/v1/notifications/stream`

Returns `200 OK` with `Content-Type: text/event-stream`. Once the server has registered the live
listener it begins the response with the SSE comment `: ready\n\n`. Each newly committed
notification for the verified passenger is sent as:

```text
event: notification
id: <opaque account-bound inbox cursor>
data: {"id":"...","title":"...","body":"...","created_at":"...","read_at":null}

```

The stream is best-effort live delivery, not a durable queue. Persistence precedes delivery. The
cursor in the SSE `id` is accepted as a `since` cursor, but is not the client's recovery
checkpoint. After receiving an SSE item, and periodically while the stream remains open (every
30 seconds), the client runs/coalesces the same paginated recovery from its checkpoint. This
recovers both an interior dropped frame when a later item arrives and a dropped trailing frame
while the connection remains open. Items received by both paths are deduplicated by
`notification.id`. After any reconnect the client starts catch-up from its recovery checkpoint;
the server does not promise `Last-Event-ID` replay.

The stream is bounded by the verified bearer session's `exp`. At expiry, the server sends
`event: auth_expired` (with an empty JSON object as data) and closes the stream without sending
further notifications for that session. An attempt to open or reconnect with an expired token
returns `401 unauthenticated`. The client must stop automatic retries on `auth_expired` or that
401 and hand off to the existing sign-in flow. Other unexpected stream closures may be retried
with a valid token and must trigger recovery from the separate checkpoint.

No account id is accepted as a stream parameter. The client must send its bearer token in the
`Authorization` header and must not put credentials in the URL. Browser clients may use
`fetch` streaming or another header-capable SSE client.

## Errors

| HTTP | `error` | Meaning |
| --- | --- | --- |
| 400 | `invalid_cursor` | `since` is malformed, cannot be decoded, or is bound to another account |
| 401 | `unauthenticated` | Missing, invalid, or expired session |
| 403 | `forbidden` | Valid session, but caller is not a passenger |
| 404 | `not_found` | Resource is absent or not owned by caller |
| 422 | `invalid_request` | Invalid target kind or request body |
| 503 | `database_unavailable` | Database cannot serve a data route |

No storage failure is translated to an empty inbox or successful mutation.

## Versioning

These are `/api/v1` routes. Adding optional fields is compatible. Changing ownership rules,
cursor ordering/meaning, duplicate semantics, or SSE event semantics requires affected-owner
review and a documented migration/versioning path under NFR-02.
