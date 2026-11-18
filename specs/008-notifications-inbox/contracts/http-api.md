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
| `GET /api/v1/notifications/stream` | Pa | Best-effort SSE of newly committed notifications |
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

Items are ordered by `(created_at ASC, id ASC)`. `next_since` is the cursor for the last item in
the page, or `null` when the page is empty.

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
  "next_since": "eyJjcmVhdGVkX2F0IjoiLi4uIiwiaWQiOiIuLi4ifQ"
}
```

The cursor is opaque and must bind both ordering values so equal timestamps cannot cause
skipped or repeated inbox rows. A malformed cursor returns `400 invalid_cursor`. A client that
disconnects or reconnects fetches the inbox again using its last cursor; the server does not
replay stored SSE frames.

### `POST /api/v1/notifications/{id}/read`

Sets `read_at` if it is null and returns the notification resource with its persisted timestamp.
Repeating the request returns the same read timestamp. The operation affects only the caller's
notification. Unknown or non-owned ids return the same `404 not_found` response to avoid
disclosing another passenger's inbox.

### `GET /api/v1/notifications/stream`

Returns `200 OK` with `Content-Type: text/event-stream`. Each new committed notification is
sent as:

```text
event: notification
id: <opaque inbox cursor>
data: {"id":"...","title":"...","body":"...","created_at":"...","read_at":null}

```

The stream is best-effort live delivery, not a durable queue. Persistence precedes delivery.
The cursor in the SSE `id` can be used as `since` on the list endpoint. After any reconnect the
client refetches the inbox; the server does not promise Last-Event-ID replay. The connection is
closed when the client disconnects; no account id is accepted as a stream parameter. The client
must send its bearer token in the `Authorization` header and must not put credentials in the
URL. Browser clients may use `fetch` streaming or another header-capable SSE client.

## Errors

| HTTP | `error` | Meaning |
| --- | --- | --- |
| 400 | `invalid_cursor` | `since` is malformed or cannot be decoded |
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
