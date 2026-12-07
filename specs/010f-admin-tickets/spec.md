# Feature 010f: ticket administration

Owner: Luís. Requirements: FR-38, FR-41, FR-43. Status: implemented, pending review.

Features 006, 007 and 011 left ticket-type editing, ticket lookup and voiding to 010. The API
routes were missing, so this slice adds them together with the page `/admin/tickets`.

## User stories

1. **Prices.** An operator changes the price of a ticket type, takes it off sale or creates a new
   one. Purchases already made keep their amount.
2. **Lookup.** An operator finds a passenger's tickets by ticket id or email.
3. **Void.** An operator voids a ticket after confirming. The validator then rejects it as used, and
   a monthly pass is not charged again.

## Acceptance

| Check | Where |
| --- | --- |
| Create, edit, off sale, invalid values, duplicate id | `services/core-api/tests/ticket_admin.rs` |
| New price on later orders only | same |
| Void is refused by the validator; repeated and concurrent voids are one change | same |
| A voided pass is never charged again, also during its retries | same |
| No audit entry, no change | same |
| Operator and administrator only | `services/core-api/tests/access_matrix.rs` |
| Page behaviour, retry after an unknown outcome, email not in a URL | `web/src/admin/tickets/TicketsPage.test.tsx` |

Contract: [contracts/http-api.md](contracts/http-api.md).

## Out of scope

Refunds, undoing a void, a void reason, and showing a voided ticket to its passenger.
