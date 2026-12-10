# Research: Portal Navigation, Wallet and Inbox

## Wallet navigation

**Decision** — Keep `/tickets` for checkout and `/wallet` and `/wallet/:ticketId` under passenger authorization. Use the issued order's `ticket_id` for the link. Resolve it against the authorized response of up to the 100 most recently issued tickets before applying display pagination. André confirmed the 100-ticket window on 2026-12-10 (FR-03, FR-43).

**Rationale** — The [006 purchase contract](../006-ticket-purchase/contracts/http-api.md) returns `ticket_id` on issuance and lists the caller's tickets newest first, with `limit` from 1 to 100. The wallet already requests `limit=100`. A ticket outside the response, a missing ticket and a ticket from another account all resolve to «Bilhete indisponível».

**Alternatives considered** — Moving checkout would break existing links. Full history and lookup outside the list would require a separately agreed producer contract.

## Inbox organization

**Decision** — Keep /notifications and use a deep link for /notifications/subscriptions. Use a URL filter for unread versus all. The bell links to the default unread view. Returning from subscription management restores the filter from the current visit.

**Rationale** — develop already keeps live delivery and confirmed read state in InboxProvider. A projection of that state avoids another cache, preserves notifications on mark-read failure and supports native back navigation. Scope subscription requests and any return navigation state to the active account.

**Alternatives considered** — Adding archive or delete would require a new persisted lifecycle and producer interface. Recreating the inbox provider on each route would restart the stream and recovery unnecessarily.

## Validator discovery

**Decision** — Keep the staff menu entry at `/admin/validator` within the operations shell. The standalone `/validator` remains the direct device entry. André confirmed this navigation on 2026-12-10 (FR-24, FR-28, FR-43).

**Rationale** — On `develop`, `AdminPage.tsx` and `App.tsx` render the same `ValidatorPage`. The operations shell preserves staff navigation, and the standalone route works without a staff session. The [007 validation contract](../007-qr-validation/contracts/validation-api.md) requires a valid device credential for submission from either route.

**Alternatives considered** — Sending staff from the menu to `/validator` would leave the operations shell. An operations-only route would remove the device's direct entry.

## Baseline

Inspected `origin/develop` at `a5fe36fd28ca497939af725162fa5cdf90fdbc80`, which includes PR #154. Source and existing regressions confirm the wallet lookup before browser pagination, inbox filter navigation and both validator entry points. The existing wallet test selects the last item in a 100-ticket response, and the staff test checks the menu link. The 101-ticket producer boundary and end-to-end route acceptance remain to be verified on the chosen candidate.
