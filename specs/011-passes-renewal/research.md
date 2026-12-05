# Research: Passes and Renewal

Decisions for [plan.md](plan.md). Each is a proposal for the Plan gate, not a stakeholder
decision. Findings about the code were read in `services/core-api` and `crates/contracts` on
2026-12-05; nothing here was run.

## R1. A `kind` on the ticket type, not a hard-coded list

- **Decision**: `ticket_types` gets `kind text NOT NULL DEFAULT 'single_ride'` with values
  `single_ride`, `pass_days`, `pass_monthly`, and `period_days integer NULL` (3 for the 3-day
  pass). Seed `3-day-pass` (600) and `monthly-pass` (3000), EUR, active.
- **Rationale**: 006 already loads the type and price from the table in one `INSERT ... SELECT`,
  so the purchase route needs no change, and the price can never come from the request (PAS-001).
  The seed comment in 0005 says the rows "arrive with feature 011".
- **Alternatives**: separate pass tables (duplicates the saga); a Rust enum keyed by id (the type
  list stops being data and feature 010's price editing, FR-38, could not reach it).

## R2. Where a pass's validity lives

- **Decision**: `tickets.valid_until timestamptz NULL`, NULL for single rides, set at issue for
  passes, and moved by renewal and by the grace period. Validation reads only this column for a
  pass, so it never touches the renewal tables or the payment provider (PAS-014).
- **Rationale**: one value answers "is this pass valid now", under the same row lock 007 already
  takes. The renewal tables hold the schedule; `valid_until` holds the consequence.
- **Alternatives**: computing validity from `pass_renewals` plus attempts (joins and branching on
  the hot validation path); a view (hides the rule from the tests that backdate rows).

## R3. The card kept for renewal

- **Decision**: for a monthly pass, the card number given at purchase is held in
  `orders.renewal_card` while the order is `pending` or `paid` (so a ticket issued by
  reconciliation after a crash still has it), then copied to `pass_renewals.card_number` in the
  issue transaction and nulled on the order. It is erased (set NULL) when renewal is cancelled,
  when the pass expires, when the order fails, and never stored for other types. No route, event
  or log carries it; `Debug` on the types that hold it is redacted like `OrderRequest`.
- **Rationale**: spec clarification 1. The 006b mock accepts only the published test numbers, so
  nothing stored is a real card number. The repository has no encryption crate (`Cargo.lock`
  has no AEAD package) and hand-made crypto is worse than none; adding a crate to protect a
  public number buys no real confidentiality.
- **Limit stated**: if a real provider replaced the mock, this design would be wrong and a
  provider token would be required. Recorded as a Complexity Tracking item and an open decision
  for Ivo.
- **Alternatives**: a payment-mock token (a 006b contract change, not agreed); an encrypted
  column (new crate and key handling for a test number); confirming every month (not FR-22).

## R4. A pass starts at purchase

- **Decision**: a 3-day pass is valid from its issue time for exactly 72 hours (an instant, not
  three calendar days). A monthly pass is valid from its issue time for one Europe/Lisbon month
  (R5). The first validation does not start or move anything for a pass.
- **Rationale**: spec clarification 2. FR-18 attaches "from first validation" to the single ride
  only. It removes an unused-pass state and the first-use race 007 needed.
- **Alternatives**: 3 days from first validation (an unused pass would need a rule for how long it
  stays unused, the same open question 007 left for the single ride).

## R5. One calendar month, computed from an anchor

- **Decision**: `period.rs` has a pure `period_end(anchor: DateTime<Utc>, n: u32) -> DateTime<Utc>`:
  take the anchor (the issue time) in Europe/Lisbon, add `n` calendar months to its date with the
  day clamped to the last day of the target month (31 Jan + 1 month = 28 or 29 Feb, 31 Jan + 2 =
  31 Mar), keep the local wall time, convert to UTC. A wall time that does not exist (spring
  forward) moves to the first valid instant after the gap; one that occurs twice (autumn) takes
  the earlier. Period `n` ends at `period_end(anchor, n)` and the next one starts there.
- **Rationale**: adding one month to the previous end would drift 31 Jan, 28 Feb, 28 Mar, 28 Apr
  for ever. A pure function with the anchor and a counter is exact and unit-testable for 28, 29,
  30 and 31 day months and the two clock changes (SC-005, NFR-11).
- **Alternatives**: a fixed 30 days (not "a month", and the Europe/Lisbon display would drift off
  the day the passenger bought it); Postgres `interval '1 month'` in the session time zone (the
  rule would live outside the code under test and depend on a setting).

## R6. A renewal attempt is a row and a deterministic key

- **Decision**: `renewal_attempts(id uuid PK, ticket_id, period_no, attempt, state, charge_id,
  created_at, decided_at)` with `UNIQUE (ticket_id, period_no, attempt)`. `id` is the charge's
  idempotency key: a v5 UUID from a fixed namespace over `ticket_id`, `period_no` and `attempt`.
  `state` is `pending`, `approved`, `declined`, `failed` (not recorded) or `late_approved`.
  The amount is read from the type at the time of the attempt.
- **Rationale**: the same key for the same attempt makes a repeated or concurrent run send the
  identical request, and the mock answers the identical stored result (006b), so at most one
  charge exists. A durable row before the call is what lets recovery find a pending attempt
  after a crash and look it up instead of charging again (PAS-006, PAS-010).
- **Alternatives**: a random key per run (a crash would lose it and a second run would charge
  again); deriving from the pass row alone (no record of a pending charge).

## R7. Attempts and schedule

- **Decision**: attempt 1 is made when the paid period ends. If it is declined, `first_failed_at`
  is set, `grace_ends_at = first_failed_at + 72 h`, and the retries are attempts 2, 3 and 4 at
  `first_failed_at + 24 h`, `+ 48 h` and `+ 71 h`. While in grace, `tickets.valid_until =
  grace_ends_at`. A decline of attempt 4 changes nothing visible: at `grace_ends_at` a final
  step expires the pass (event `expired`, card erased, status `expired`). An approval at any
  attempt sets the new period to continue from the old `period_end` (period `n + 1`), resets the
  attempt state and moves `valid_until` to the new end.
- **Rationale**: spec clarification. The last retry an hour before the end leaves an hour to
  resolve an unknown outcome and no gap on approval. The `expired` event is sent at the end of
  the grace, when the pass actually stops, so a notice never says "expired" while the pass still
  validates.
- **Event numbering**: `attempt` in the event is the attempt number (1 to 4).
- **Alternatives**: retries at 24, 48, 72 hours with the third at the grace end (an approval
  would arrive after validity ended, leaving a gap); retries counted from the period end (a late
  job would shorten the grace).

## R8. A renewal may start only shortly after the period ends

- **Decision**: attempt 1 may start only while `now < period_end + 24 h`. If the job was down
  longer, the pass expires at that point with no charge. Retries never start after
  `grace_ends_at`.
- **Rationale**: spec edge case "must not charge for periods that have long passed". 24 hours is
  the retry spacing: a job that missed a day has missed a whole retry anyway. This is a plan
  default, not a stakeholder number.
- **Alternatives**: no limit (a restart after a week would charge a stale month); the 72 hour
  grace (would let a first charge fall as late as the grace end, and then has no room for retries).

## R9. Unknown outcomes and late approvals

- **Decision**: a charge that times out or whose response is lost leaves the attempt `pending`;
  the job's next run looks it up by key, as 006's reconciler does: approved completes it,
  declined handles it as a decline, "not recorded" after `PENDING_STUCK_SECS` (reused from 006)
  becomes `failed` and is handled as a decline, unknown (provider down) changes nothing. A
  `pending` attempt blocks the next attempt of the same pass. If the grace period ends with the
  last attempt still unknown, the pass expires. An approval found afterwards sets the attempt to
  `late_approved`, does not extend the pass, emits no event and is logged by id for staff
  follow-up. No refund exists.
- **Rationale**: PAS-006 and spec clarification. Extending a pass the passenger was told had
  expired would contradict the `expired` event they already received.
- **Limit stated**: a passenger can be charged for a month they did not get if the provider
  records an approval after our deadline. It is the cost of having no refund; a stretch goal.
- **Alternatives**: extend the pass late (contradicts the sent event); retry with a new key
  (could double charge).

## R10. Validation of passes

- **Decision**: `decide()` gets the ticket's `valid_until`, set only for a pass (a ticket with one is a
  pass, and `ticket_types.kind` is not read on the validation path). For a pass: voided is
  `used`; a journey on this bus within `RESCAN_SECONDS` is a rescan (unchanged); otherwise
  `now < valid_until` is accepted, and `now >= valid_until` is rejected `expired`. The accepted
  journey is `first` when `first_validated_at` is null and `transfer` after that; the recorded
  `valid_until` of the validation is the pass's. `first_validated_at` is set once, as for single
  rides, and means "first journey" only. The single-ride branch is untouched.
- **Rationale**: spec clarification 3 and 007's plan, which left pass validity to 011 and made
  the token and result shapes independent of the ticket type. Reusing `first` and `transfer`
  keeps the append-only `validations` constraints as they are.
- **Contract wording**: `transfer` on a pass means a later journey, on any bus. 007's contract
  text is annotated, not changed.
- **Alternatives**: a new `journey` kind (changes 007's constraints and tests); not validating
  passes (the pass could not be used).

## R11. The event and its identity

- **Decision**: `PassRenewal` stays `core.v1.pass.renewal`, schema version 1, and gains an
  optional `next_attempt_at: Option<DateTime<Utc>>` (set for `retry_scheduled`, absent
  otherwise, omitted when absent). The envelope id is `pass_event_id(ticket_id, period_no,
  attempt, outcome)`, a v5 UUID like `ticket_event_id`. Each decided step enqueues its event in
  the same transaction with `outbox::enqueue`.
- **Rationale**: a stable id makes redelivery the same event for 008's processed-id inbox
  (FR-35), and a rolled-back step publishes nothing (PAS-009). `next_attempt_at` lets the
  notification say when the next try is. Omitted-when-absent deserialises on old consumers in v1.
- **Open with Ivo**: 008's draft says `retry_scheduled` creates no notification, which FR-34's
  "renewal failure" contradicts. Not decided here.

## R12. Time

- **Decision**: no clock abstraction. Pure functions take `now`. The job's `renew_once(state,
  now)` takes `now` for its due test, and tests pass a chosen instant. Inside a transaction the
  recorded times are `now` as passed (not `now()` in SQL), so a test can drive a whole renewal
  history in one run; the production loop passes `Utc::now()`. Integration tests also backdate
  columns with SQL, as 006 and 007 do.
- **Rationale**: matches `decide()` and the repo's tests, and meets "no accelerated clock"
  (NFR-11): the system time is never changed, only the argument in tests.
- **Alternatives**: a `Clock` trait (a new pattern for one feature); `faketime` (not portable to
  the Windows and container setups the team uses).

## R13. The job and its lease

- **Decision**: `passes::job::run` is spawned in `main.rs` beside `purchase::reconcile::run`.
  Config `RENEWAL_INTERVAL_SECS` (default 30) and `RENEWAL_LEASE_SECS` (must exceed the payment
  timeout), positive integers, invalid values refused like `PurchaseConfig`. Each pass is taken
  with `UPDATE pass_renewals SET lease_until = ... WHERE ticket_id = $1 AND (lease_until IS NULL
  OR lease_until < now) RETURNING ...`, the pattern of `purchase::saga::claim`, in batches of 50
  ordered by `next_attempt_at`. The charge is made outside any open transaction; the result is
  written in one transaction guarded by the attempt state, so a stale lease holder cannot apply
  a step twice.
- **Rationale**: two instances can both run the job (PAS-010) and the payment call cannot sit
  inside a transaction (006b requires releasing connections before long calls).
- **Built as**: the due scan also lists every pass that has an attempt `pending`, whatever its
  `next_attempt_at` says, so an unresolved charge is always looked up, also after the passenger
  cancelled (PAS-018). A disabled account is treated as renewal switched off (PAS-016).

## R14. Cancel and read

- **Decision**: the reserved `DELETE /api/v1/tickets/{id}/renewal` (`Pa`) switches renewal off:
  `renewal_enabled = false`, `card_number` NULL, and if in grace `next_attempt_at =
  grace_ends_at` so only the expiry step remains; otherwise `next_attempt_at = period_end` and the
  step at that time expires the pass. It answers `204`, repeating it answers `204` and changes
  nothing, and a missing, foreign, non-monthly or already expired pass answers `404`. Pass state
  is read through new optional `valid_until` and `renewal` fields on the existing
  `GET /api/v1/tickets`; no new route and no matrix row to add.
- **Rationale**: the matrix already reserves the cancel row (AUTH-009, own tickets only). Adding
  fields to an existing response is additive; a new route would need matrix review.
- **Alternatives**: `POST .../renewal/cancel` (not the reserved shape); a pass-specific read
  route (needs a new matrix row for no gain).
