# 009d Passenger Consumer Contract

The producer references are `specs/006-ticket-purchase/contracts/http-api.md`, `specs/011-passes-renewal/contracts/pass-api.md`, and `specs/012-occupancy/contracts/http-api.md` on `develop`. This document describes the planned consumer behavior for those versioned interfaces.

| Interface | Consumer behavior |
| --- | --- |
| `GET /api/v1/ticket-types` | Present supported products and server prices. Render older single-ride payloads safely when `kind` is absent. |
| `POST /api/v1/orders`, `GET /api/v1/orders/{id}` | Use the existing authenticated 006 flow and original idempotency key. Uncertain purchase stays recoverable. A declined outcome is terminal and does not create a wallet entry. |
| `GET /api/v1/tickets` | Show the current account's tickets, optional pass validity and monthly renewal details. Clear private data on account change and ignore late obsolete responses. |
| `DELETE /api/v1/tickets/{id}/renewal` | Offer for eligible enabled monthly passes. Suppress overlapping requests, accept repeat `204`, then refresh the wallet. On timeout, re-read state before offering a retry. Handle `401`, `403` and `404` without revealing foreign ticket details. |
| Live trips and SSE `snapshot` / `trip` | Accept old, null and current `occupancy_level` payloads. Treat absent or invalid levels as unknown and apply updates by dated trip, including after reconnect. |
| `GET /api/v1/trips/{id}/occupancy` | Verify, with producer tests or a real Compose API response, the public `dated_trip_id`, `active`, `level` and `as_of` response, inactive and unavailable cases. A `503 occupancy_unavailable` carries `Retry-After: 3`; keep browsing available. The map uses the live feed. Validate live-feed consumption through the existing map and stream client. Endpoint evidence establishes only the producer behavior. |

Format UTC instants in Europe/Lisbon. Keep published service-date values separate from the local calendar date calculated for default UI selections.

For SC-002, cancellation without an in-flight renewal payment leaves the validity end unchanged and disables future renewals. Under 011 PAS-018, an already in-flight payment can settle successfully after cancellation. Show the paid extension returned by the wallet and keep future renewals disabled. In both cases the wallet uses the authoritative response after reload.

The live stream reconnects with a fresh snapshot. Replace trip state on snapshot and remove ended trips. Match both the dated trip and current vehicle IDs when rendering the map so a replaced vehicle cannot inherit its successor's occupancy.

For next departures around Lisbon midnight, retain the 001 contract's lookup of both the previous and current service dates. Use the UTC instant for ordering and group repeated hours by offset in the departure board.

For SC-001, the existing owner-authenticated order lookup precedes replay. If an order is absent, submit the original product and request intent with the original idempotency key. A pending or paid response can still require reconciliation. A duplicate interaction while recovery is in progress creates no second purchase intent. Keep any raw card input out of session storage and evidence.

For SC-002, distinguish a confirmed DELETE with a failed wallet refresh from a DELETE with an unknown outcome. Re-read the current owner’s wallet before resending an uncertain cancellation. Only offer the action for an enabled, eligible monthly pass. Invalidate checkout and wallet work on account change so a late response cannot update the new account’s view.
