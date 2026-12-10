# Portal Navigation Validation Quickstart

## Setup

Use the [repository README](../../README.md) to start a disposable Compose project. Prepare two synthetic passenger accounts, a staff account and a registered validator device. For the wallet boundary, provision at least 101 test tickets for one passenger with distinct issuance times and retain the IDs of the 100th and 101st newest tickets. Use a valid single-ride test credential from the [007 producer](../007-qr-validation/contracts/validation-api.md) for the validator checks.

Run the focused web suites and the producer's wallet ownership, ordering and limit test. Set `DATABASE_URL` to disposable PostgreSQL for the producer test, as for the workspace suite.

```sh
(cd web && npm ci && npm test -- src/pages/TicketPage.test.tsx src/pages/InboxPage.test.tsx src/admin/AdminPage.test.tsx src/validator/ValidatorPage.test.tsx)
cargo test -p core-api --locked --test purchase_buy tickets_are_the_callers_own_newest_first_and_limited
```

Run the final checks on the selected candidate. For custom Compose ports, set the same port variables in the local environment used by the smoke script.

```sh
(cd web && npm ci && npm run lint && npm run typecheck && npm test && npm run build)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo doc --workspace --no-deps --locked
cargo build --workspace --locked
python3 -m unittest discover -s tests -v
test -f .env.portal-017 || cp .env.example .env.portal-017
docker compose --env-file .env.portal-017 -p portal-017 up --build -d --wait
python3 scripts/smoke.py
```

| Criterion | Browser and system checks |
| --- | --- |
| SC-001 | Open checkout, follow **Os meus bilhetes** and return. With at least 101 tickets, verify the authenticated list returns 100 in newest-first order. Open the 100th newest ticket by link, including after signing in as its owner. Verify links to the 101st, a ticket from the second account and a missing ID all show «Bilhete indisponível». Buy another ticket with the wallet already at capacity and verify the issued-ticket link opens the new ticket. Simulate an uncertain purchase response, navigate away and reload, and confirm only one purchase. Verify pass validity and applicable renewal actions. |
| SC-002 | Start with one read and one unread notification. Open the bell and verify one item, then two in Todas. Fail a mark-read request and verify the prior state; retry, reload and verify zero unread and two total. Navigate to Gerir subscrições and back, exercise its form, and verify filter restoration, continued live delivery and account isolation. |
| SC-003 | Sign in as authorized staff and follow **Validador**. Confirm `/admin/validator` opens while the operations navigation stays visible. With fresh test tickets and the registered device credential, verify acceptance through the panel and through direct `/validator` without a staff session. Verify a rejection using a separate test ticket. Repeat submission attempts at each entry with missing or invalid device credentials and confirm zero successful validations. |

Repeat navigation on desktop and a narrow viewport using keyboard and browser Back. Stop `notifications` in the disposable project and verify checkout or wallet requests still work. Restart `notifications` and verify a missed notification is recovered once and confirmed read state is preserved. Record the candidate SHA, results, environment skips and review evidence in [the evidence log](../../docs/evidence/ai-log.csv).
