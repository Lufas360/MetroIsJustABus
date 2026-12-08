# 009c Validation Quickstart

## Setup and automated checks

Use a disposable Compose project with the reviewed 009c revision and 008
notifications, the seeded operator and synthetic passenger accounts. Record
revision and image IDs. Use the [README](../../README.md) for environment
configuration and the [008 quickstart](../008-notifications-inbox/quickstart.md)
for backend fixtures and operator events.

```text
npm ci --prefix web
npm --prefix web run lint
npm --prefix web run typecheck
npm --prefix web test -- src/api/inbox.test.ts src/pages/InboxPage.test.tsx
npm --prefix web test
npm --prefix web run build
docker compose up --build -d --wait
python scripts/smoke.py
```

Run the README formatting, Clippy, workspace unit/doc and process checks for
the review revision, or link verified checks for identical backend sources.

## Browser acceptance

1. From `/notifications`, sign in as a synthetic passenger. Add a line,
   stop and dated trip. Add the same line twice and verify one saved entry.
   Reload, remove each subscription, and reload again.
2. Keep a subscribed inbox open. Use the operator flow to create a matching
   disruption and measure delivery within 10 seconds on a healthy stack.
   Mark the message read and reload to confirm persistence.
3. Interrupt the browser connection. Create three matching interruptions
   while disconnected. Reconnect and verify all three appear once. In
   a separate run, drop the last stream frame without closing the connection
   and verify periodic recovery. Verify a notification committed during
   the startup barrier and an invalid checkpoint recover without duplicates.
4. Open an authenticated stream without sending `: ready`. Verify
   fallback begins at the first 30-second tick and a failed HTTP request
   times out after 10 seconds with no immediate retry. If the stream closes
   first, verify immediate fallback and a stream reconnect after 5 seconds.
   Deliver `: ready` on a later connection. Verify fallback stops, catch-up
   resumes from the checkpoint and confirmed items and read state remain.
5. Repeat access under signed-out, staff, expired and switched sessions.
   Return HTTP `401` from the stream and an inbox request in separate runs.
   In both cases verify sign-in handoff, data cleared and no retry.
   Verify no prior account items remain and automatic retry stops on expiry.
   Induce a failed mutation and verify last confirmed data remains visible.

Record which acceptance cases used real delivery and which used controlled
transport interruption. Log revision, commands and observed results before
independent review. Reference the previous evidence for `03ce78c` when useful.

## Additional release gates

- Once dated trip routing is agreed and implemented, trigger matching
  disruptions for line, stop and dated trip subscriptions separately. Include
  a different dated instance of the same planned trip and an older event
  without instance identity. Confirm exact-date delivery and legacy behavior.
- Pause only the notifications component in the disposable stack. Verify
  core browsing remains available. Restore notifications and verify the inbox
  resumes without duplicate or missing persisted rows.

## Review remediation checks

- **C1:** Hold the initial subscription GET. Verify loading is shown and an
  attempted submit sends no POST. Release the GET, subscribe and confirm one
  visible entry. Repeat with an account switch before the delayed GET returns.
- **U1:** Return a transient failure on mark-read. Verify the item stays unread.
  Retry successfully and confirm that replay and reload preserve the read state.
- **U2:** Fail subscription listing while the inbox loads successfully. Verify
  the list error has its own retry. Return an empty successful list and check the
  empty message. Use Atualizar subscrições on a confirmed list. Verify refresh and cancellation cannot overlap, a failed refresh retains the confirmed list,
  and that retry leaves the inbox checkpoint and stream intact.

Run the focused page and protocol suites, then lint, typecheck, the full web
suite and build. Repeat the affected scenarios in disposable Compose and record
the tested SHA and outcomes in the evidence log.
