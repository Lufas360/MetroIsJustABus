# Feature Specification: Portal Navigation, Wallet and Inbox

**Created**: 2026-12-09

**Status**: Draft

**Input**: Follow-up to 009d covering validator navigation, wallet access and inbox organization.

## Clarifications

### Session 2026-12-10

- Q: Should the wallet let a passenger consult tickets older than their 100 most recent tickets? → A: Show up to the 100 most recently issued tickets. A direct link outside that list shows «Bilhete indisponível». (FR-03, FR-43. Decision confirmed by André in chat.)
- Q: When staff select Validador in the operations menu, should they stay in the operations panel or open the standalone page? → A: Open `/admin/validator` within the operations panel. Registered validation devices retain direct access via `/validator`. Both entry points require valid device credentials to submit validations. (FR-24, FR-28, FR-43. Decision confirmed by André in chat.)

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Buy a fare and open the wallet (P1)

A passenger can buy a fare on a checkout page and go directly to their wallet to retrieve or manage it. Test by opening checkout with an existing wallet, completing one purchase and opening the issued ticket.

1. Given a signed-in passenger with existing tickets, checkout shows the purchase controls and an **Os meus bilhetes** link. Selecting it opens the passenger's wallet.
2. Given a purchase that has issued a ticket, checkout shows a direct link to that ticket in the wallet. A purchase still awaiting confirmation has no issued-ticket link.
3. Given a ticket or pass in the wallet, the passenger can access its existing details and any applicable actions, including renewal management. Returning from the wallet to checkout does not duplicate or discard a purchase in progress.
4. Given a passenger with more than 100 issued tickets, the wallet shows up to the 100 most recent, with the newest first. A direct link to an older ticket outside that list shows «Bilhete indisponível», the same result as a link to a missing ticket or another passenger's ticket.

### User Story 2 - Read notifications and manage subscriptions (P2)

A passenger can find new notifications quickly and reach their subscriptions when needed. Test with one unread notification, one read notification and an existing subscription.

1. Opening the notification bell opens the inbox on **Por ler**. **Todas** shows both read and unread notifications for the current passenger.
2. Once a notification is confirmed read, it disappears from **Por ler** and remains available under **Todas** after reload. A failed action leaves its last confirmed state visible and offers recovery.
3. **Gerir subscrições** opens the subscription list and form. Returning to the inbox shows notifications again and preserves the last filter within that visit.
4. An empty **Por ler** filter tells the passenger there are no unread notifications and offers **Todas**. Existing unread delivery and account isolation still apply when switching sections or accounts.

### User Story 3 - Reach the validator from the operations area (P3)

An authorized staff user can find the validator next to the administration tools. A validation device can continue to open the existing direct entry point. Test staff navigation, the direct device flow and an unauthorized attempt to validate.

1. Given a staff user who can open the operations area, selecting **Validador** opens `/admin/validator` and keeps the operations navigation available.
2. Given a registered validation device using the direct `/validator` entry, it can validate a ticket and see the outcome and reason under the existing authorization rules.
3. Given a passenger or a user without valid device credentials, a navigation link or direct address grants no permission to submit a validation.

### Edge Cases

- A purchase confirmation without an issued ticket leaves the checkout in its existing recovery flow.
- Loading and failure states are distinguishable from an empty wallet or inbox.
- After an account change, a delayed response cannot display the previous passenger's tickets, notifications or subscriptions.
- Existing direct validator links remain usable for the validation device workflow.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (FR-03, FR-43)**: Give checkout and the signed-in passenger's wallet distinct destinations. Provide an **Os meus bilhetes** link from checkout and a direct link to the issued ticket after confirmation. Limit the wallet and direct ticket selection to the passenger's 100 most recently issued tickets. Use the same «Bilhete indisponível» result for an older ticket outside the list, a missing ticket and a ticket owned by another passenger.
- **FR-002 (FR-03, FR-22, NFR-03)**: Keep ticket details, applicable pass validity and renewal actions in the wallet. Preserve the existing purchase recovery and renewal behavior across navigation.
- **FR-003 (FR-33, FR-43, NFR-03)**: Open **Por ler** from the bell, offer **Todas**, and use the persisted read status. Keep confirmed read notifications available under **Todas** and show state changes only after confirmation.
- **FR-004 (FR-32, FR-43)**: Provide a distinct **Gerir subscrições** destination from the inbox for viewing, adding and removing subscriptions.
- **FR-005 (FR-24, FR-28, FR-43)**: Open the validator within the operations panel at `/admin/validator` from the **Validador** menu entry. Retain the standalone `/validator` entry for registered devices. Require valid device credentials to submit a validation from either entry.

### Key Entities

- **Wallet** — Tickets and passes belonging to the signed-in passenger.
- **Inbox notification** — A passenger's persisted notification with a confirmed read status.
- **Subscription** — A passenger's saved notification target.
- **Validator** — The existing ticket scanning workflow, tied to a registered device.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: From checkout, one link opens the wallet. A confirmed purchase exposes one direct link that opens the correct issued ticket. Reopening checkout during purchase recovery creates no duplicate purchase. With 101 issued tickets, the link for the 100th newest opens that ticket, and the link for the 101st shows «Bilhete indisponível».
- **SC-002**: With one read and one unread fixture, the bell opens a view with one notification and **Todas** shows two. After confirming the unread fixture as read and reloading, **Por ler** is empty and **Todas** still shows two. The subscription destination is one action from the inbox.
- **SC-003**: The **Validador** entry opens `/admin/validator` and the operations navigation remains available. A registered device can validate using `/validator`. Attempts without valid device credentials produce zero successful validations at either entry.

## Assumptions

- The existing checkout, wallet, inbox, subscription and validator flows are dependencies. The wallet includes the pass actions from 009d when those actions are available on the implementation base.
- This increment uses the persisted read status and the **Por ler** and **Todas** filters to organize notifications. Individual archiving, deletion and bulk read actions are outside this increment.
- This increment covers the three navigation and organization decisions requested. The password visibility controls are tracked separately.
