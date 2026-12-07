# Quickstart: Verify Staff network and schedule editing

See [implementation handoff](handoff.md) for completed and pending verification. See [spec.md](spec.md) for passing outcomes. Use the README development identities and a disposable Compose project with isolated mapped ports/volumes for mutation tests. Run PostgreSQL-backed tests with the CI-style `DATABASE_URL` set to an isolated local database with privileges to create test databases. Confirm the web origin, no private access tokens in evidence, and route wiring by the integration owner.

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

- Run `cargo test -p core-api --test network_edit --test network_validate --test network_embedded --locked` with PostgreSQL where applicable and `python3 scripts/network_e2e.py` and `python3 scripts/network_e2e.py --recovery` using its [001 quickstart](../001-network-and-schedules/quickstart.md). Exercise public and staff reads through nginx after every representative mutation.
- Run the producer tests with `cargo test -p core-api --test network_staff_search --test access_matrix --locked`. Load deterministic fixtures with more matches than a page across each of the five collections, plus retired items of each kind, empty and future timetables and an inactive-kind timetable and trip. Verify all IDs exactly once on fixed data, matching literal wildcard input, empty results, query errors, mismatched cursor, uninitialized network and store recovery. Verify that search changes no database rows, audit entries or outbox events and leaves the public route results as expected. Test denied roles against the real HTTP transport, including an invalid query supplied with denied credentials.
- In a disposable Compose data set, create a line and stops, a variant, timetable and trip in dependency order, then edit each via staff detail. Verify public date/kind behavior, 24+ hour departures, null arrival, attribution and that staff can search for and open retired, empty, future and inactive-kind fixture records without knowing their IDs. Retire from trip outward and test blocked retirement first.
- Use two staff sessions for version conflicts; inspect `current`, edit rejection, `problems` and actionable `used_by`. Drop a successful response once, reconcile by stable ID, and verify only one version increment/audit effect. Check role refusals, a core/storage outage and phased replacement recovery. Never change staging or production data.

After the search producer and #59 shell forward-port join the integration base, use the real `/admin/network` path and browser network responses for acceptance. Also exercise paging, filter resets, stale responses, read retry after simulated loss and role/expiry guard behavior in the normal web proxy path. In web tests, exercise the rendering and fetch path with contract-shaped fixtures. Capture actual local/CI output and distinguish blocked or skipped checks in `docs/evidence/ai-log.csv`. [README](../../README.md).
