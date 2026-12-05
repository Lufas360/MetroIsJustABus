# Feature Specification: Passes and Renewal

**Feature Branch**: `011-passes-renewal`
**Created**: 2026-12-05
**Status**: Draft
**Input**: Team plan feature 011 (owner Miguel); FR-18 (3-day pass and monthly pass), FR-22, FR-34 (renewal events), NFR-11; access matrix FR-43. Depends on 006 ticket-purchase (built) and the 008 notifications-inbox plan (PR #83, event contracts).

## Context

A passenger can buy two products besides the single ride: a **3-day pass** (EUR 6.00) and an auto-renewing **monthly pass** (EUR 30.00). A pass is bought through the same purchase saga as a single ride ([006](../006-ticket-purchase/spec.md): order PENDING, payment, PAID, ticket ISSUED, one idempotency key end to end), and its QR code is shown and validated like a ticket's ([007](../007-qr-validation/spec.md)). What is new here is the life of a pass: how long it is valid, what happens when the monthly pass reaches the end of its period, and what the passenger is told.

A monthly pass renews itself by charging the payment mock again. If the charge fails, the system retries up to three times over three days while the pass stays valid, and then lets it expire. Each outcome (renewed, failed and will retry, expired) is announced as a domain event so [008 notifications-inbox](../008-notifications-inbox/spec.md) can tell the passenger, and the passenger can cancel renewal at any time.

This feature is the core backend: pass products, pass validity, renewal, cancellation and the events. The passenger pages that sell and show passes belong to 009d, the notification delivery to 008, and the admin ticket lookup to 010. The payment provider is the virtual service of [006b](../006b-payment-mock/spec.md); no real money moves.

## Relevant Requirements

- FR-18: 3-day pass EUR 6.00 and monthly pass EUR 30.00, stored in cents, one flat price per type, no discounts. The single ride is already in 006.
- FR-19 and FR-21: the purchase saga and reconciliation of 006 apply to passes unchanged: one idempotency key, never double charge or double issue.
- FR-22: monthly passes auto-renew through the mock payment; a failed renewal is retried up to 3 times over 3 days while the pass stays valid, then the pass expires; the passenger is notified; renewal can be cancelled.
- FR-34: the passenger is notified of renewal success or failure and of pass expiry. This feature produces the events; 008 turns them into notifications.
- FR-35 (consumer side): at most one notification per user per event, so each renewal outcome must be exactly one event with a stable identity, even when a job runs twice.
- FR-43: access follows the [002 access matrix](../002-auth-roles-devices/contracts/access-matrix.md); a passenger reaches only their own passes.
- FR-04, FR-26, FR-28 (007): validation of a pass reuses the 007 decision, token and result shapes.
- NFR-11: times are stored in UTC and shown in Europe/Lisbon time; the 3-day and monthly boundaries are tested across midnight and clock changes.
- NFR-03, NFR-09, NFR-10: timeouts, retries, duplicates and restarts keep data consistent; events go through the transactional outbox; purchase and validation keep working when the stream or notifications are down.
- D-03: monthly pass auto-renews; a failed renewal retries 3 times over 3 days with a grace period.

## Clarifications

### Session 2026-12-05

These three questions had no answer in the requirements. The owner was away, so each was first settled with the default below. **Miguel Santos, owner of 011, reviewed these answers and the other plan choices (retry times, renewal window, late approval, event field) and approved them all on 2026-12-05.** That is the feature owner's approval, not a stakeholder decision and not the Plan gate: Ivo's review of the stored card and the other owners' approvals in `plan.md` are still open. Each answer is recorded again in `plan.md` and `research.md`.

- Q: How is the card paid for a renewal when the passenger is not present? → A: For a monthly pass with renewal on, core keeps the card number of the purchase (a payment-mock test card; the mock accepts only the published test numbers and real cards do not exist in this system) in a dedicated column that no route, event or log ever exposes, uses it only for renewal charges, and erases it when renewal is cancelled or the pass expires or the purchase fails. It is not encrypted, because the repository has no encryption library and the numbers are public test values; a real card would need a provider token instead. This is a scoped exception to 006's "card never stored", needed because the payment mock accepts only a card number. Alternatives: a card reference held by the payment mock (needs a 006b contract change, Ivo's), or asking the passenger to confirm each renewal (not automatic, so not FR-22).
- Q: When does the 3-day pass start? → A: At purchase (issue time). FR-18 ties "from first validation" only to the single ride. A pass that starts at purchase needs no unused state and no first-use race. Alternative: 3 days from first validation, like the single ride.
- Q: At what times are the retries made, and when does the grace period end? → A: The first attempt is at the end of the paid period (attempt 1). If it is declined, the grace period ends 72 hours after that failure and the retries (attempts 2, 3 and 4) run 24 hours, 48 hours and 71 hours after it. The last retry is an hour before the grace ends so that an approval leaves no gap and an unknown outcome has an hour to be resolved. "Retry up to 3 times" is read as three retries after the first attempt.
- Q: What does an approved renewal do to the period when it happens late, inside the grace period? → A: The new period starts when the previous one ended, so the passenger pays a full month and keeps no gap; the days already used in the grace period count against the new month.
- Q: What if a renewal outcome is still unknown when the grace period ends? → A: The pass expires at the end of the grace period and the `expired` event is recorded. If the provider later reports an approval for that attempt, it is recorded as an exception for staff follow-up and never extends the pass; refunds are not part of this feature.
- Q: Is accepting passes at validation part of this feature? → A: Yes, minimally: a pass inside its period is accepted for any number of journeys and is never consumed; outside its period it is rejected as expired. Without it a pass could not be used. The 007 token, result shapes and 2-minute rescan rule are reused unchanged.

## User Scenarios & Testing

### User Story 1 - Buy a 3-day or monthly pass (Priority: P1)

A signed-in passenger buys a 3-day pass or a monthly pass with a card and sees it among their tickets, with its period.

**Why this priority**: Without a pass there is nothing to renew, and the pass is the critical path to 009d and the pass part of validation.

**Independent Test**: With a seeded passenger and the approved test card, purchase each pass type, then list the passenger's tickets and read the pass details.

**Acceptance Scenarios**:

1. **Given** a signed-in passenger, **When** they buy a 3-day pass with an approved card, **Then** an order reaches ISSUED, exactly one ticket of type 3-day pass exists on their account, the amount charged is 600 cents in EUR and the end of its period is 3 days after issue.
2. **Given** a signed-in passenger, **When** they buy a monthly pass with an approved card, **Then** exactly one monthly pass exists with automatic renewal on, the amount charged is 3000 cents in EUR and the end of its first period is shown.
3. **Given** the public ticket types are read, **When** no one is signed in, **Then** the single ride, the 3-day pass and the monthly pass are listed with their prices in cents, and prices come from the system, never from the request.
4. **Given** a declined card, a timeout card or a response-lost card, **When** a pass is bought, **Then** the passenger gets exactly the outcomes 006 defines (no ticket and no charge, "outcome not yet known" with lookup, one ticket after retry or reconciliation), and the same key never charges twice.
5. **Given** a request without a valid session, or from a non-passenger role, **When** it buys or lists passes, **Then** it is refused as the access matrix defines and no order is created.

---

### User Story 2 - A monthly pass renews itself (Priority: P1)

When a monthly pass reaches the end of its period with renewal on, the system charges the payment mock for the next month, extends the pass without a gap, and announces the renewal.

**Why this priority**: This is the core of FR-22 and the behaviour that makes the monthly pass different from a ticket.

**Independent Test**: Seed a monthly pass whose period ends in the past (using the controllable clock of the job), run the renewal job with the approved card, and read the pass and the outbox.

**Acceptance Scenarios**:

1. **Given** a monthly pass with renewal on whose period has ended and a card that is approved, **When** the renewal job runs, **Then** exactly one charge of 3000 cents is made, the next period starts when the previous one ended (no gap, no overlap), and one `renewed` event is recorded in the same transaction.
2. **Given** the renewal job runs twice, or on two instances at once, for the same period, **When** both reach the pass, **Then** at most one charge, one new period and one event exist for that period.
3. **Given** the service stops after the charge was approved and before the period was extended, **When** it restarts, **Then** the renewal is completed once from the recorded charge, with no second charge.
4. **Given** a pass whose renewal is switched off, **When** its period ends, **Then** no charge is made and the pass expires at the end of the period.
5. **Given** the payment mock is down or slow, **When** a renewal is attempted, **Then** the outcome is unknown, no period is granted on an unconfirmed payment, and the attempt is completed or failed later without a second charge.

---

### User Story 3 - A failed renewal is retried, then the pass expires (Priority: P1)

When a renewal charge is declined, the passenger keeps a valid pass during a grace period while the system retries up to three times over three days; if every retry fails, the pass expires.

**Why this priority**: FR-22 and D-03 define this grace behaviour exactly, and it is where money, validity and notification meet.

**Independent Test**: Use a declined card on a monthly pass, run the job at the planned retry times, and watch pass validity, the attempt count and the events through to expiry; repeat with a card that becomes approved on a retry.

**Acceptance Scenarios**:

1. **Given** a renewal that is declined, **When** the first attempt fails, **Then** the pass stays valid, one `retry_scheduled` event is recorded with the attempt number and the next attempt time is set.
2. **Given** a pass in its grace period, **When** a retry is approved, **Then** the pass is renewed, the next period continues without a gap from the end of the previous one, and one `renewed` event records the attempt that succeeded.
3. **Given** a pass in its grace period, **When** the third retry fails, **Then** the pass expires at the end of the grace period, validation no longer accepts it, and one `expired` event is recorded.
4. **Given** a pass in its grace period, **When** validation is attempted before the grace period ends, **Then** the pass is still accepted.
5. **Given** a pass that expired, **When** the job runs again, **Then** nothing changes: no charge, no event.
6. **Given** a failed renewal, **When** the passenger reads their pass, **Then** they see that renewal failed, how many attempts remain and the date the pass will expire, in Europe/Lisbon time.

---

### User Story 4 - Cancel renewal (Priority: P2)

A passenger turns automatic renewal off for their monthly pass; it stays valid until the end of the period it paid for and then expires, and nothing more is charged.

**Why this priority**: Required by FR-22, but a passenger can hold a monthly pass without it.

**Independent Test**: Cancel renewal as the owner, as another passenger and as a visitor; run the job past the period end and confirm no charge.

**Acceptance Scenarios**:

1. **Given** a monthly pass with renewal on, **When** its owner cancels renewal, **Then** renewal is off, the stored card is erased, the pass stays valid until the end of the paid period and no charge is ever made after it.
2. **Given** the same request is repeated, **When** the pass already has renewal off, **Then** the result is the same and nothing changes.
3. **Given** a pass in its grace period, **When** its owner cancels renewal, **Then** no further retry is made and the pass expires at the end of the grace period; the passenger is not charged again.
4. **Given** another passenger, a device or no session, **When** they cancel renewal on a pass that is not theirs, **Then** it is indistinguishable from a missing pass and nothing changes.
5. **Given** a cancelled or expired pass, **When** its owner wants it again, **Then** they buy a new pass; reactivating a cancelled pass is not offered.

---

### User Story 5 - Announce renewal and expiry (Priority: P2)

Other components learn each renewal outcome without the pass depending on them.

**Why this priority**: Required for FR-34 but not for a passenger to hold or renew a pass.

**Independent Test**: Run renewals that succeed, fail and expire, read the outbox and the stream, then stop the event stream and notifications and confirm renewal still works.

**Acceptance Scenarios**:

1. **Given** a renewal outcome is decided, **When** it is committed, **Then** exactly one `core.v1.pass.renewal` event (`renewed`, `retry_scheduled` or `expired`) is recorded in the same transaction through the outbox and published afterward.
2. **Given** the event stream is unavailable, **When** a renewal runs, **Then** the pass is still renewed or expired, and the event is published once the stream recovers with no loss.
3. **Given** the transaction rolls back, **When** the renewal fails to commit, **Then** no event is published.
4. **Given** the same outcome is delivered again to a consumer, **When** it carries the same event identity, **Then** it is the same event and a consumer that deduplicates creates one notification (FR-35).

---

### User Story 6 - Validate a pass (Priority: P2)

A validator accepts a valid 3-day or monthly pass for any number of journeys inside its period and rejects an expired one.

**Why this priority**: A pass is only useful if it can be used; it follows 007 and does not block purchase or renewal.

**Independent Test**: Fetch a pass's QR token as its owner, validate it repeatedly as a validator before and after the period end, and read the validation history.

**Acceptance Scenarios**:

1. **Given** a valid 3-day or monthly pass, **When** a validator submits its token, **Then** the result is accepted, the pass is not consumed and the validation is recorded with the pass, the validator, the bus and the time.
2. **Given** the same pass is scanned on several buses inside its period, **When** each is validated, **Then** each is accepted and recorded as a journey.
3. **Given** a pass one second before and at the end of its period (or of its grace period), **When** it is validated, **Then** it is accepted and then rejected as `expired`.
4. **Given** the pass is scanned again on the same bus less than 2 minutes after an accepted validation, **When** it is submitted, **Then** the 007 rescan rule applies and no new journey is recorded.

### Edge Cases

- A monthly pass bought at 31 January: the next period boundary is the last day of the shorter month; months of 28, 29, 30 and 31 days are tested (clamped, not rolled over).
- A period or grace boundary that falls at midnight in Europe/Lisbon, during the March and October clock changes, and one second before and after: UTC is stored, the boundary is exact (NFR-11).
- A 3-day pass bought just before midnight is valid for 3 days of real time (72 hours, or the Europe/Lisbon rule the plan fixes once), not three calendar days.
- A renewal job that was down for more than 24 hours after a period ended (one retry spacing): it must not charge for periods that have long passed; the pass is expired, not renewed late.
- A passenger cancels renewal while a renewal charge is still unresolved and the charge is later approved: they paid, so that period is granted, and nothing further is charged.
- A passenger who buys a second monthly pass while holding one: each is an independent pass with its own renewal; no merging.
- A deleted or disabled account: no renewal is attempted and the pass expires at the end of its period.
- A pass that is validated while a renewal charge is being made: validation depends only on the pass's committed validity and never waits on the payment provider (NFR-10).
- An approved renewal charge whose response is lost: the lookup by idempotency key finds the approval and the renewal completes once.
- Retry times: the three retries are spaced over the three days; a run that is late must not skip a retry or make two at once.
- The event for a `retry_scheduled` outcome exists even though the 008 draft currently does not notify it (see Assumptions).
- The stored card belongs to the purchase only: a card that is erased (cancel, expiry) can never be read again, and a failed purchase never stores one.

## Requirements

### Functional Requirements

- **PAS-001** (FR-18, FR-43): The system MUST offer a 3-day pass at a flat 600 cents and a monthly pass at a flat 3000 cents, both EUR, no discounts, with prices set by the system; the public ticket-types listing MUST include them.
- **PAS-002** (FR-19, FR-21): A pass MUST be bought through the 006 purchase saga unchanged: one idempotency key end to end, never a double charge or a double issue, with the same failure, timeout and reconciliation behaviour.
- **PAS-003** (FR-18): A 3-day pass MUST be valid for 3 days of real time from its issue, measured by the server clock, with the boundary at exactly the end of the period expired.
- **PAS-004** (FR-22): A monthly pass MUST have a period starting at its issue; its length is one calendar month in Europe/Lisbon time (clamped to the last day of a shorter month) with the boundary stored in UTC. The month rule MUST be defined once and used for both the first period and every renewal.
- **PAS-005** (FR-22): With renewal on, the system MUST charge the payment mock the monthly price once for the period that follows, using one idempotency key per renewal period and attempt so that a repeat of the job never charges twice, and MUST extend the pass from the end of the previous period without a gap or overlap.
- **PAS-006** (FR-22, NFR-03): A renewal that is approved MUST grant exactly one new period; an unknown payment outcome (timeout, lost response, provider down) MUST grant nothing, and the attempt MUST be completed or failed later by asking the provider for the outcome by its idempotency key, as 006 does.
- **PAS-007** (FR-22, D-03): When a renewal charge is declined, the pass MUST stay valid and the system MUST retry up to 3 times, 24, 48 and 71 hours after the first failure; if every retry fails, or an outcome is still unknown when the grace period ends 72 hours after the first failure, the pass MUST expire at the end of that grace period and validation MUST stop accepting it. A late approval of an attempt that has expired MUST NOT extend the pass and MUST be recorded for staff follow-up. A late or repeated job MUST NOT make a retry twice or skip one.
- **PAS-008** (FR-22): The owner of a monthly pass MUST be able to switch renewal off; the pass then stays valid until the end of the period already paid (or of the grace period) and no charge is made after it. Switching off again MUST change nothing, and renewal MUST NOT be reactivated for a cancelled or expired pass.
- **PAS-009** (FR-34, NFR-09): Each renewal outcome (`renewed`, `retry_scheduled`, `expired`) MUST be recorded exactly once as a `core.v1.pass.renewal` event in the same transaction as the change it announces, with a stable event identity per pass, period and attempt, and published through the transactional outbox.
- **PAS-010** (FR-22, NFR-03): Renewal MUST be safe to run repeatedly and by more than one instance at once: at most one charge, one new period and one event per renewal attempt.
- **PAS-011** (FR-43): A passenger MUST be able to read the state of their own passes (period end, renewal on or off, attempts used, grace end, expiry) and cancel renewal on them; another account's pass MUST be indistinguishable from a missing one. New routes MUST be added to the access matrix with its contract owners' review.
- **PAS-012** (FR-04, FR-18): Validation MUST accept a pass for any number of journeys inside its period (or grace period), never consume it, and record each validation as 007 does; a pass outside its period MUST be rejected as `expired`.
- **PAS-013** (NFR-11): Every pass boundary (period end, grace end, retry times) MUST be stored in UTC and shown in Europe/Lisbon time, and MUST be correct across midnight, month lengths and the clock changes.
- **PAS-014** (NFR-10): Purchase, renewal and validation MUST keep working when the event stream or notifications are down; validation MUST never wait on the payment provider.
- **PAS-015** (NFR-03): Responses, events and logs MUST NOT expose card details, and renewal failures MUST give a distinct, non-sensitive reason (declined, outcome unknown).
- **PAS-018** (FR-22, NFR-03): An approved charge of an unresolved renewal attempt MUST grant its period even if the owner switched renewal off in the meantime; no further charge follows. Cancelling never discards a payment that was approved.
- **PAS-016** (FR-22): Renewal MUST NOT be attempted for a pass whose renewal is off, whose account is disabled, or whose grace period has already ended.
- **PAS-017** (NFR-03): The card kept for renewal MUST be stored only for a monthly pass with renewal on, MUST sit in a dedicated column that no response, event or log ever contains (no encryption: only public test card numbers exist, stated as a limit), MUST be used only for that pass's renewal charges, and MUST be erased when renewal is cancelled or the pass expires.

### Key Entities

- **Pass**: a ticket of type 3-day or monthly, owned by one account, with the end of its current period, and for a monthly pass whether renewal is on, how many failed attempts the current period has and when the grace period ends.
- **Renewal attempt**: one charge for one period of one pass, identified by an idempotency key made from the pass, the period and the attempt, with its outcome (approved, declined, unknown) and the attempt number.
- **Renewal event**: the announcement of `renewed`, `retry_scheduled` or `expired` for a pass, with the account, the attempt and a stable identity (existing `PassRenewal` contract).
- **Renewal card**: the card number kept for one monthly pass while renewal is on, never exposed and erased when renewal ends.
- **Ticket type** (from 006): the single ride, the 3-day pass and the monthly pass, with price in cents.

## Success Criteria

### Measurable Outcomes

- **SC-001**: A passenger with an approved card can buy each pass type once, sees it on their account with the right price charged (600 and 3000 cents) and the right period end.
- **SC-002**: Across at least 20 runs of the renewal job for one period, including concurrent ones, exactly one charge, one new period and one event exist.
- **SC-003**: With a card that is always declined, a monthly pass stays valid through the grace period, three retries are made over three days, the pass expires after the last, and exactly three `retry_scheduled` events and one `expired` event are recorded; with a card approved on a retry, exactly one `renewed` event is recorded and the pass has no gap.
- **SC-004**: After the service is stopped between an approved renewal charge and the period extension and restarted, every approved charge ends with exactly one new period and no declined or unknown charge extends a pass.
- **SC-005**: Boundary tests at one second before and after period end and grace end pass for months of 28, 29, 30 and 31 days, across midnight and both clock changes in Europe/Lisbon.
- **SC-006**: Every renewal event matches a committed renewal outcome one-to-one, including after a restart or stream outage; none is published for a rolled-back change, and no cancelled pass is charged.
- **SC-007**: No passenger can read or cancel another passenger's pass, and unauthenticated or wrong-role calls are refused as the access matrix specifies.
- **SC-008**: After renewal is cancelled or a pass expires, no card number remains readable for that pass, and no log or response in the test suite contains a card number.

## Assumptions and Scope

- The 006 purchase saga, the 006b mock and the 007 validation are used as built; a pass is a ticket whose type carries a period instead of a single use. The extra tables and columns are plan decisions.
- A renewal is first attempted when the paid period ends. If it is declined, the grace period lasts 72 hours from that failure and the three retries are 24, 48 and 71 hours after it (see Clarifications); the pass stays valid until the grace period ends when it has not been renewed. This is one reading of "3 retries over 3 days" and is an assumption pending a stakeholder answer.
- Renewal begins only after the period ends, so a passenger is never charged early; there is no proration and no refund.
- A cancelled pass cannot be reactivated; the passenger buys a new one. Refunds are a stretch goal and not part of this feature.
- The three clarification answers above (stored test card, 3-day start at purchase, minimal pass validation) were made while the owner was away and were approved by the owner (Miguel Santos) on 2026-12-05. The stored-card answer still needs Ivo's review as owner of the payment contract.
- The existing `PassRenewal` event (`renewed`, `retry_scheduled`, `expired`, with ticket, account and attempt) is the contract. FR-34 asks for notice of renewal failure, but the 008 draft marks `retry_scheduled` as processed without a notification; 008's owner and this feature's owner settle that in review. The event also has no next-attempt time; adding one is a plan decision.
- The passenger pages for buying and showing passes are 009d; notification delivery is 008; admin ticket lookup and void are 010; audit entries are 013; none is added here.
- Only the payment mock is used; no real card is ever processed and no real money moves.
- All times are real time: there is no accelerated clock, and tests that need other dates use a controllable clock source for the job, not a changed system time.
