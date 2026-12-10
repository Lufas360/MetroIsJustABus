# Acceptance quickstart

Use a disposable Compose stack on the current candidate. Prepare two passenger accounts, two service dates for one planned trip, a variant that skips an affected stop, and accepted and rejected validation fixtures. Run focused Vitest suites for wallet, journeys and schedules, then the web, Rust, process and Compose commands in the repository README.

1. For SC-001, create a dated cancellation and a stop-scoped diversion through the staff API. Compare the affected and unaffected dates and variants in the browser, including a trip past midnight. Fail the disruptions request, verify schedules still work, restore the service and close the alerts. Verify they clear on refresh.
2. For SC-002, open the owner's ticket, paginate without repeating rows and verify Lisbon time including offset during the repeated hour. Fail a later page and retry. Switch ticket or account with a request pending. Verify foreign, missing and malformed IDs, empty history and session expiry.
3. Re-run the wallet, QR and renewal regressions after adding history. Record source SHA, real or simulated dependencies, actual results and independent review in `docs/evidence/ai-log.csv`.
