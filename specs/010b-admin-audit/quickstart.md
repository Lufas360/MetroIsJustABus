# Quickstart: Verify Administrator audit page

Future implementation verification. These runtime checks were planned on 2026-12-05. See [spec.md](spec.md) for passing outcomes. Use the README development identities and a disposable Compose project with isolated mapped ports/volumes for mutation tests. Run PostgreSQL-backed tests with the CI-style `DATABASE_URL` set to an isolated local database with privileges to create test databases. Confirm the web origin, no private access tokens in evidence, and route wiring by the integration owner.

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

- Run `cargo test -p core-api --test audit_access --test audit_read --test audit_privacy --test audit_write --test history_visibility --locked` with PostgreSQL. Run `python3 scripts/audit_e2e.py` against the direct local core origin in a disposable environment (adjust `CORE_URL` if needed). The script asserts a supplied `X-Forwarded-For` value, which nginx overwrites by design. Verify the page and real API traffic separately through the web proxy. Keep skipped checks distinct from passes.
- Open the audit page through nginx as administrator. Generate disposable security, disruption and network actions, test combined exact filters and traverse pages while new head rows arrive. Check audit summary/absence handling, repeated Lisbon hour offsets, empty results and invalid query recovery.
- As operator, passenger or unauthenticated user, direct-open the route and inspect requests and DOM. Use a valid development device credential to check server refusal without an audit payload. Simulate 503 or expired session on a later page and verify retry or immediate purge respectively.

Once the focused #59 prerequisite and route wiring are integrated, verify shared fleet, device protections and session behavior alongside this slice. Use the real `/admin/audit` path and browser network responses for acceptance. In web tests, exercise the rendering and fetch path with contract-shaped fixtures. Capture actual local/CI output and distinguish blocked or skipped checks in `docs/evidence/ai-log.csv`. [README](../../README.md).

## Local implementation checks (2026-12-05)

- Web lint, type check, all 101 Vitest tests and production build passed. Vite reported a chunk size warning. Audit tests cover projected fields and Lisbon DST offsets, direct-route authorization, exact filters, duplicate paging, late responses, retry, 422, 403, 401 and local session expiry.
- Rust formatting, Clippy, workspace build, documentation build and workspace tests passed. The first workspace run lacked `DATABASE_URL`. The rerun on a disposable PostgreSQL cluster passed 863 tests, including the audit access, read, privacy, write and history-visibility suites. The process/Python suite ran 119 tests with 1 skipped (the opt-in Docker-backed payment persistence test).
- The direct-core audit E2E script passed 35 assertions with the local PostgreSQL cluster. The core-only smoke command passed. The same-origin Vite proxy and real core made the audit and device flows available to Chromium. Browser checks passed for anonymous, passenger, operator and admin access, mixed security, network-summary and disruption projections, combined filters, 422 recovery, empty results, continuation with an inserted head row, a simulated 503 and same-cursor retry, simulated 401 teardown, and unlinked validator registration, key issue, list refresh, navigation, revoke, disable and logout. Browser harness retries corrected the type combobox selector and scoped the device card to the unique test identifier so rows from prior runs could coexist. The corrected run passed.
- Docker Compose configuration parsed successfully. The Docker daemon socket timed out without a reply, and the isolated Compose startup stalled and was stopped. Full Compose smoke, nginx browser verification and Docker-backed payment persistence remain unverified. Independent teammate review remains pending.
