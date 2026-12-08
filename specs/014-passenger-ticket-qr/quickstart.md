# Validation Quickstart

## Setup and checks

Use a reconciled revision with the 006/006b demo purchase flow and the agreed
007 producer and validator. Record checkout and images. Follow the
[README](../../README.md) to start the disposable Compose stack and the [007 quickstart](https://github.com/Lufas360/MetroIsJustABus/blob/develop/specs/007-qr-validation/quickstart.md) to register a validator to a test bus.
Use synthetic passenger accounts and the documented [demo
payments](../006b-payment-mock/quickstart.md). Use a phone to present the QR
and a camera-capable validator on HTTPS or localhost. Use the documented
seeded validator and bus in a disposable environment.

```text
npm ci --prefix web
npm --prefix web test -- src/api/ticketQr.test.ts src/pages/TicketQrView.test.tsx src/pages/TicketPage.test.tsx src/pages/AccountPage.test.tsx
npm --prefix web run lint
npm --prefix web run typecheck
npm --prefix web test
npm --prefix web run build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
python -m unittest discover -s tests -v
docker compose up --build -d --wait
python scripts/smoke.py
```

## Acceptance through nginx

1. **SC-001/004.** Buy an approved single ride and open it from `/tickets`.
   Confirm the ticket identity and scan from the phone screen on the
   registered validator. Repeat for five distinct purchases and record each
   first scan. With the wallet already loaded and healthy, time selection to
   visible QR using touch and keyboard. Each must complete within 10 seconds.
2. **SC-002.** Verify signed-out, expired-session and non-owner access.
   Delay the response for ticket A while opening B, leaving the view or
   switching accounts. Allow the delayed response to finish and verify A's QR
   never appears. Run producer ownership checks independently of the UI.
3. **SC-003.** Induce a timeout and a temporary service error while loading
   the QR. Restore service and retry once for each failure. Verify the same
   ticket appears and zero additional orders are created. Exercise invalid
   success data and service-declared ineligibility with contract fixtures.
4. **SC-005.** Rescan the accepted ticket on the same bus inside the 007
   duplicate window. Use a fresh ticket for concurrent validation and assert
   one consumed ride. Use same-bus concurrent scans in the producer integration suite to observe the race
   and distinguish idempotent repeats from independent validation attempts.
5. Confirm that a declined or pending order does not offer a QR for that order.
   Confirm QR reads do not charge, issue, consume or extend a ticket.

Record actual results, revisions and environmental limits in
[the evidence log](../../docs/evidence/ai-log.csv). Fixture tests and physical
camera acceptance provide separate evidence. Independent review is required
before marking the milestone Built.
