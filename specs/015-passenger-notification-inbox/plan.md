# Implementation Plan — Passenger Notification Inbox (009c)

**Review branch** `009c-passenger-notification-inbox` (PR #150) | **Date** 2026-12-08 | [Specification](spec.md)

## Summary

Integrate the passenger subscription and inbox flows against the versioned 008
notification service. The working frontend was already integrated in `03ce78c`
above `develop` at `f123561`. Finish contract alignment and verify the review
revision before claiming acceptance.

## Technical Context

| Area | Context |
| --- | --- |
| Language and runtime | TypeScript, React, Vite, Node.js 22+ |
| Dependencies | 001 network catalog, 002 bearer sessions, 005 disruptions, 008 notification service |
| Storage | Service-owned subscriptions and inbox. Account-scoped session-storage recovery checkpoint and items with in-memory fallback. |
| Testing | Vitest and Testing Library, Chrome and disposable Compose with real core, NATS and notifications |
| Target | Existing passenger web on desktop and mobile |
| Performance | A matching committed alert appears within 10 seconds in the healthy demo. |
| Constraints | Account isolation, exclusive opaque HTTP cursor, serialized recovery, duplicate-safe operations |
| Scope | Passenger in-app inbox, read state and line, stop and dated trip subscriptions |

## Constitution Check

| Principle | Before design | After design |
| --- | --- | --- |
| I. Independent deployment | Use the existing service and proxy boundary. | Keep notification failure local to the inbox. |
| II. Traceability | FR-32, FR-33, FR-42, FR-43, FR-46 and NFR-03 apply. | Verify each specification criterion and record observed results. |
| III. Contract first | 008 owns the versioned interface. | Gate review readiness on ready-first recovery and live-payload handling, or documented agreement with the 008 owner on equivalent behavior. Keep the measured dated-trip delivery separate from contract acceptance. T004 requires confirmation from at least one of the 005 and 008 owners. |
| IV. Failure-aware correctness | Streaming may lose frames and HTTP reads may fail. | Exercise duplicate subscriptions, delayed list responses, read and list retries, stream recovery and account changes. |
| V. Verified delivery | Prior checks apply to the observed revision. | Revalidate on the review revision and record independent review. |

## Project Structure

- [Research and decisions](research.md)
- [Data model](data-model.md)
- [Consumer contract](contracts/inbox.md)
- [Validation quickstart](quickstart.md)

Frontend entry points are `web/src/pages/InboxPage.tsx` and the existing app,
account and sign-in routes. The consumer transport and cache are in
`web/src/api/inbox.ts`. Preserve the 008 service, migrations and event ownership.

## Implementation and Acceptance Sequence

1. Confirm the branch baseline and review the current consumer against the
   008 contract. Align ready-first recovery and the HTTP fallback policy in
   [the consumer contract](contracts/inbox.md). Consumer work can proceed
   while T004 seeks agreement on the dated trip mapping.
2. Keep the existing subscriptions, read state and auth handoff. Preserve
   confirmed state across failed requests and abort work when the session ends.
3. With the proposed mapping documented for 005 and 008 review (T004), add the
   005 emission test in `services/core-api/tests/disruptions/events.rs` and
   the compatibility and matching tests (T011) before producer changes
   (T012). Verify exact-date delivery and isolation from another date of
   the same planned trip. Add the page-level HTTP `401` acceptance case.
   Run the quickstart against the final revision and record results.
4. Obtain independent review before marking 009c Built.


## Review remediation for PR #150

| Finding | Design | Acceptance check |
| --- | --- | --- |
| C1 | Keep subscription listing independent from inbox replay. Require a successful initial list before enabling subscription mutations. Guard both handlers and the list retry with synchronous request ownership so list requests and subscription mutations cannot overlap. Keep mark-read independent. Ignore responses superseded by navigation or a session change. | Hold the initial GET, attempt to subscribe, and observe zero POSTs until the list is ready. Allow the POST and confirm exactly one entry remains visible. Cover late list responses after switching accounts. |
| U1 | Apply a mark-read response only after server confirmation. On failure keep the item unread and its control available for retry. Replay preserves a confirmed read timestamp. | Fail the first mark-read request, verify the item remains unread with feedback, then retry and verify the confirmed timestamp survives replay and reload. |
| U2 | Track initial loading, a confirmed list (including empty), and list failure separately. Retry listing from a dedicated control. Keep the last confirmed list visible during refresh and failure. | Fail the list while inbox replay succeeds. Show a list error and a dedicated retry. Show empty only after a successful empty response. Check that retries preserve the inbox checkpoint and ignore old-session responses. |
| I1 and I2 | Record the review branch and historical baseline. Keep the evidenced Compose result and T004 owner confirmation distinct. | Check branch references and the single-owner approval rule against the consumer contract and tasks. |

Implement the controlled regressions in `web/src/pages/InboxPage.test.tsx` first,
then update `web/src/pages/InboxPage.tsx`. Keep the existing 008 HTTP and SSE
interfaces and the exact-date mapping. Run the remediation scenarios in the
[quickstart](quickstart.md) and record results at the reviewed SHA before T015.

### Post-design constitution check

The design stays within passenger web and reuses the 008 service boundary (I).
C1 and U2 trace to FR-32 and NFR-03. U1 traces to FR-33 and NFR-03 (II).
The consumer contract documents request sequencing with the existing versioned
interfaces (III). Tests cover delayed responses, sessions, failures and retry
(IV). Record actual runs and keep owner confirmation and independent review
open until evidence is available (V).
