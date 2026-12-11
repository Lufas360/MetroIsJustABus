# PR #118 validation

Run on the reconciled checkout based on current develop. Record the source
SHA and, for Compose runs, the image revisions. Use a disposable Compose
project with the core API, passenger web and payment mock configured per
the [README](../../README.md) and [006b quickstart](../006b-payment-mock/quickstart.md).
Use seeded or synthetic passengers and the documented demo cards.

## Automated checks

```powershell
npm.cmd --prefix web ci
npm.cmd --prefix web test -- src/pages/TicketPage.test.tsx
npm.cmd --prefix web run lint
npm.cmd --prefix web run typecheck
npm.cmd --prefix web test
npm.cmd --prefix web run build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
docker compose config --quiet
```

Run the README's process and container checks too. In the targeted tests,
verify blocked storage produces an announced error and zero order
requests, then permits a purchase once storage is restored. Test both a
404 lookup that replays the original key and an existing order that
resolves by lookup with a single POST and a single displayed ticket.

## Browser through nginx

1. Open `/tickets` signed out, sign in as a passenger and verify return
   to the wallet. Verify the API fare, keyboard access to the payment
   selector and controls, and a clear refusal for a verified operator.
2. With the approval demo method, buy once. Verify an issued order, one
   new matching ticket and a refreshed wallet. Reload and verify ownership
   with a second synthetic passenger. Verify paging in a wallet with at
   least four tickets and record the 100-ticket window.
3. Use the decline method. Verify the refusal is announced and no new
   ticket appears. Use the slow approval method and verify eventual
   issuance with one matching ticket. Record intermediate states actually
   observed and use the automated test for any transition missed in the browser.
4. If testing a lost browser response, let the real POST reach the API,
   discard only its response in the browser harness and then reload.
   Verify lookup uses the original UUID, the purchase appears once and
   the browser sends no second POST when the order already exists. Label
   this as induced transport failure with real producer responses.

Record commands, revisions, outcomes and limitations in the evidence log.
Before merge, verify the published diff against develop, mergeability,
green CI and independent approval covering the final revision.
