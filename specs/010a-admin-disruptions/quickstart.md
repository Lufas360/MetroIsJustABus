# Quickstart: Verify Staff disruption console

See [spec.md](spec.md) for passing outcomes and [validation.md](validation.md) for the worker results. Use the README development identities and a disposable Compose project with isolated mapped ports/volumes for mutation tests. Run PostgreSQL-backed tests with the CI-style `DATABASE_URL` set to an isolated local database with privileges to create test databases. Confirm the web origin and route wiring by the integration owner. Keep private access tokens out of evidence.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --locked
python3 -m unittest discover -s tests -v
(cd web && npm ci && npm run lint && npm run typecheck && npm test && npm run build)
docker compose up --build -d --wait
python3 scripts/smoke.py
```

- Run `cargo test -p core-api --test disruptions --locked` with PostgreSQL (see the [005 quickstart](../005-disruptions/quickstart.md)) and `python3 scripts/disruptions_e2e.py`. Report run failures and scripts' skipped prerequisites separately.
- In Compose through passenger-web, use operator and admin sign-in and direct navigation. Exercise filter, paging, a telemetry-created disruption, lag indication, manual creation, edit, close, explicit reactivation and final dismissal. If closure set an end time in the past, extend or clear the end when reactivating. Check passenger reads and server history for the effects that the producer records.
- Intercept a successful create reply after the request reaches core, then retry with the captured key, account and unchanged body. Confirm the same ID and one create history/audit entry. In two staff browser sessions, force a stale-version edit and verify latest-state comparison without overwriting. Simulate an unavailable list or mutation and then restore core/store.

Once the focused #59 prerequisite and route wiring are integrated, verify shared fleet, device protections and session behavior alongside this slice. Use the real `/admin/disruptions` path and browser network responses for acceptance. In web tests, exercise the rendering and fetch path with contract-shaped fixtures. Capture actual local/CI output and distinguish blocked or skipped checks in `docs/evidence/ai-log.csv`. [README](../../README.md).
