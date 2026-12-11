# Passenger journey alerts and ticket validation history

## User stories

- **US1 (P1)** A passenger sees cancellations and diversions when browsing timetables or planning a trip. A cancellation is visibly marked and never offered as a runnable journey. A diversion identifies the affected trip using the published description.
- **US2 (P2)** A signed-in passenger opens validation history from the details of an accessible ticket and can review accepted and rejected validations newest first.

## Requirements

- **FR-001 (FR-02, NFR-11)** Match disruption scopes and validity periods to the dated journey or stop call. Preserve existing live delay information.
- **FR-002 (FR-02, NFR-03)** Keep schedules usable during disruption API failures. Distinguish stale information from a confirmed absence of alerts, and clear ended or closed alerts after refresh.
- **FR-003 (FR-46, FR-43, NFR-11)** Display the ticket owner's validation time in Europe/Lisbon, vehicle, result and available rejection reason. Support cursor pagination, empty history, and a uniform unavailable state for missing, malformed or foreign tickets.
- **FR-004 (FR-43, NFR-03)** Preserve loaded history on page failure. Cancel or ignore requests after a change of ticket or account. On session expiry, allow renewed sign-in and return to the same ticket detail.

## Acceptance

- **SC-001** A dated cancellation applies to its exact occurrence, including after midnight. A stop diversion applies only to variants calling there within its validity. Adjacent dates and unaffected variants remain usable. Timeout and closure recovery behave as specified.
- **SC-002** Two passenger accounts cannot read each other's histories. Verify accepted, rejected and empty results, both occurrences of a repeated Lisbon hour, two pages without duplicates, retry without losing loaded data, and session change during a delayed response.
