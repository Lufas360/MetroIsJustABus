# Feature Specification — Passenger Notification Inbox (009c)

**Review Branch**: `009c-passenger-notification-inbox` (PR #150)

**Implementation baseline**: `009c-inbox-integration` at `03ce78c`

**Created**: 2026-12-08

**Status**: Draft

**Input**: Implement the next passenger-web increment for its own PR.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Follow a service (P1)

A signed-in passenger subscribes to a line, stop or dated trip and can later
remove that subscription. The passenger can independently test this flow by
selecting one of each kind, reloading the page and cancelling them.

1. With an available target selected, subscribing adds it to the saved list.
2. Repeating the same subscription leaves one entry. Cancelling removes it
   after the server confirms the cancellation, and it stays removed on reload.
3. Changing the trip date or line resets the pending trip selection.

### User Story 2 - Receive and read notifications (P2)

A subscribed passenger sees a matching disruption in the open inbox and marks
it as read. Test independently with a pre-existing subscription and a synthetic
disruption that matches it.

1. A matching notification appears while the inbox is open. Marking it read
   persists after reload.
2. After an interrupted connection, reconnecting fills the gap without
   duplicates. During a failure the passenger can retry.
3. A disruption targeting a specific dated trip instance reaches the
   passenger subscribed to that instance. A subscription to the same planned
   trip on another date receives no notification for it.
4. An anonymous, staff or expired session sees no passenger data. Switching
   accounts never displays the previous account's items or subscriptions.

### Edge Cases

- A failed request leaves the previous confirmed subscription or read state visible.
- An empty inbox is distinguishable from loading or a failed request.
- Notifications delivered more than once appear as a single item.

## Requirements *(mandatory)*

- **FR-001 (FR-32)**: Let passengers create, list and cancel subscriptions to
  lines, stops and dated trips. Keep one subscription per passenger and target.
- **FR-002 (FR-33)**: Show persisted notifications in the signed-in passenger's
  inbox, update the open inbox and persist read state.
- **FR-003 (FR-42, FR-43, FR-46)**: Restrict the inbox and subscriptions to the
  signed-in passenger's own data. Clear private data on session loss.
- **FR-004 (NFR-03)**: Recover missed notifications without duplicates, provide
  loading and failure feedback and permit retry without losing confirmed state.

### Key Entities

- **Subscription** — One passenger's saved line, stop or dated trip.
- **Notification** — A message owned by a passenger with a delivery time and read state.

## Success Criteria *(mandatory)*

- **SC-001**: A passenger can add and cancel each of the three subscription
  types. Repeating the same target leaves exactly one entry.
- **SC-002**: In a healthy demo, a committed matching notification appears in
  the open inbox within 10 seconds, and marking it read survives reload.
  For an alert targeting a dated trip, verify delivery to the matching
  instance and zero delivery to a subscription for the same planned trip
  on a different date.
- **SC-003**: After a controlled connection interruption, all three messages
  sent during the gap are visible once each after recovery.
- **SC-004**: Across anonymous, staff, expired and switched sessions, zero
  notifications belonging to another passenger are shown.

## Assumptions

- The 008 increment provides persisted delivery and subscription ownership.
- This increment covers in-app notifications and depends on passenger sign-in.
- The 10-second demo target is an acceptance target for a healthy local run.
