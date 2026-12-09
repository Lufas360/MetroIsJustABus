# 009c Consumer Contract

The [008 HTTP API](../../008-notifications-inbox/contracts/http-api.md) and
[notification events](../../008-notifications-inbox/contracts/events.md)
remain authoritative.

| Operation | Consumer behavior |
| --- | --- |
| List, add and delete subscriptions | Use the active passenger session. Merge successful creates by ID, including an existing subscription returned for a duplicate. Apply deletion after confirmation. |
| List notifications with `since` | Page serially to empty, merge by ID and save the consumed page and cursor together. On `400 invalid_cursor`, clear the stale cursor and perform one fresh recovery. |
| Mark read | Apply the resource returned by the service after success. Keep the confirmed read state on retry or replay. |
| Notification stream | Bearer header, wait for `: ready` before normal catch-up, merge notification payloads and schedule catch-up after live delivery, reconnect and every 30 seconds. Only consumed HTTP pages advance the checkpoint. |
| `401` or `auth_expired` | Stop retry and recovery work, remove account data and use the sign-in flow. The account ID never goes in the URL or body. |

### Routing and status comparison (T002)

Nginx routes `/api/v1/subscriptions*` and `/api/v1/notifications*` to
notifications with response buffering disabled and a one-hour read timeout.
The browser uses these same-origin paths and sends the session as
`Authorization: Bearer <token>`. The stream requests `text/event-stream`
and uses the server's `: ready` comment as the listener registration barrier.

Subscription creation consumes either 201 or the idempotent 200. A successful
204 confirms cancellation. Inbox and read responses consume the returned JSON.
HTTP 401 and the stream's `auth_expired` end the session. HTTP
`400 invalid_cursor` triggers the bounded replay reset. Other non-success
responses, including 403, 404, 422 and 503, surface as failures without replacing
confirmed data. The committed baseline eagerly read HTTP and used live frames
only as wake-ups. T007 to T010 verify the ready-first, live-merge replacement.
The 30-second readiness deadline is a local policy. See the dated-trip decision below for the T004 disposition.

### Unread indicator in the application header

A signed-in passenger uses one inbox stream and one recovery checkpoint across
routes. The header bell opens the inbox and shows an indicator while any
notification is unread. A newly delivered unread item triggers the indicator
again. Only a confirmed mark-read operation can clear the read action for that
item. Subscription requests remain scoped to the inbox page. The inbox
reconciles persisted notifications when the passenger returns to the application.

### Recovery without a ready stream

- Start normal catch-up after the first valid `: ready`. If the connection
  fails or closes first, enter HTTP fallback immediately. If it stays pending
  or opens without `: ready`, abandon that attempt at the first 30-second
  reconciliation tick measured from its start, and enter fallback. After a
  previously ready stream fails, start fallback immediately. Reconnects do
  not restart the fallback clock.
- On entry to fallback, start one serialized HTTP catch-up from the current
  checkpoint. Page to empty with a 10-second timeout per request. On timeout
  or transient HTTP failure, end the pass and retry on the next 30-second
  recovery tick. Coalesce triggers while a pass is running, and allow at
  most one automatic fallback pass to start on each tick. Give an
  `invalid_cursor` response one restart from the beginning per pass. A
  repeated invalid cursor ends the pass. There is no separate retry count
  across ticks while the session remains valid.
- Reconnect 5 seconds after each non-authentication stream failure, close
  or readiness timeout. When a new stream emits `: ready`, cancel fallback
  scheduling and coalesce one normal catch-up with any in-flight pass.
  Resume the healthy stream's periodic reconciliation and merge live
  messages by ID. Advance the checkpoint only after consuming an HTTP page.
  A timeout, reconnect or cursor reset retains confirmed items and read
  state for the same account. A reset discards the cursor, never reuses a
  different account's checkpoint, and merges replayed items by ID.
- HTTP `401`, stream `auth_expired`, local expiry, logout, account change
  or leaving the application stops both loops and aborts in-flight requests.
  Clear private data on session loss or account change. Late responses
  from the previous session cannot update or repopulate the inbox.

The 30-second interval comes from 008 periodic reconciliation. Using its
first tick as a readiness deadline is a 009c consumer policy, not an 008
readiness guarantee. The 10-second request timeout and 5-second stream
reconnect reuse the current 009c client values. The healthy delivery target
in SC-002 is separate from failure recovery.

## Consumer remediation (C1, U1, U2)

- Serialize subscription listing with subscription mutations within each
  passenger session. After a successful list, Atualizar subscrições starts a refresh. On failure, Voltar a carregar subscrições retries only listing.
- Expose loading, confirmed empty and failure as distinct outcomes. Preserve
  the last confirmed list through refresh or refresh failure. Drop pending
  results on session change.
- If mark-read fails, keep the previously confirmed read state and allow
  retry on the same notification. Consume the server timestamp after success.

## Cross-service change for dated trips

Version 1 adds an optional `dated_trip_id` to `DisruptionChanged`. The 005
producer emits its stored 001 instance ID when the matching planned trip is
still an event scope. The 008 consumer adds the instance as an exact `trip`
target alongside existing exact scope matches and deduplicates recipients.
Planned-only events keep their existing matching. They do not fan out to
subscriptions for dated instances.

The requester authorized implementation before owner review. On 2026-12-08,
Ivo (`ivo-a2033`, owner of 008) accepted T004 in his
[PR #150 review](https://github.com/Lufas360/MetroIsJustABus/pull/150).
His decision was based on reviewing his side of the change and the reported
validation. He did not report a local run.
