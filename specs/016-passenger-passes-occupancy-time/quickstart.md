# 009d Validation Quickstart

## Setup and checks

Use the repository README toolchain, Node.js 22+ and Docker Compose v2. Use a disposable Compose stack with a free port set and synthetic passengers. Copy `.env.example` to a new local `.env` if needed and use its configured `WEB_PORT` (default 8082). Use the 006b test card catalogue and the 011/012 fixtures on the implementation base.

```sh
(cd web && npm ci && npm run lint && npm run typecheck && npm test && npm run build)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
python3 -m unittest discover -s tests -v
docker compose up --build -d --wait
python3 scripts/smoke.py
```

Run the 011 producer contract and the 012 occupancy scenarios from their feature quickstarts. In the disposable stack, verify that interrupting notifications preserves core use and that notifications recover after restoration, using the README process checks.

## Passenger acceptance

| Criterion | Steps and expected outcome |
| --- | --- |
| SC-001 | In the browser purchase both passes as a seeded passenger, verify the displayed prices and reopen the wallet. Try a declined test card and verify no pass. Exercise a committed purchase with a lost response and duplicate submission; retry the original intent and compare wallet and test payment ledger for exactly one pass and one charge. |
| SC-002 | Cancel an enabled monthly pass, repeat the operation, then reload. Without an in-flight renewal, check renewal is disabled and the original validity end is retained. Separately, use the 011 PAS-018 producer fixture to control a pending renewal, cancel, then settle it successfully. Reload the wallet and verify the authoritative paid validity extension, renewal still disabled, and no subsequent renewal attempt. Drop the cancellation response and verify wallet reconciliation. Check signed-out, wrong-role and separate passenger access; no foreign details or changes. |
| SC-003 | Drive known levels with the producer's synthetic door counts. Verify low, medium and full on the matching dated trip and unknown on a trip with no data. Check no exact count or capacity, that full allows checkout, and that browsing stays usable during loss of occupancy input and recovers after a valid update. Exercise legacy and null values through the normal live-map feed and verify reconnection with a fresh snapshot. Separately run the 012 passenger HTTP producer tests or capture real Compose API evidence for the public endpoint, including inactive, malformed and unavailable responses. Record endpoint and live-map evidence separately. |
| SC-004 | Use Lisbon and a second browser time zone. Verify `2026-07-01T23:30:00Z` displays as July 2 at 00:30 in Lisbon while a fixture's published July 1 service date survives. Check spring conversion from 00:59 to 02:00 Lisbon on March 29 and autumn instants `2026-10-25T00:30:00Z` and `2026-10-25T01:30:00Z` render as distinguishable 01:30 departures in instant order. Repeat date and clock checks across schedules, live trips and wallet validity where applicable. |

Record the candidate SHA, inputs, observed outcomes, blocked checks and reviewer disposition in `docs/evidence/ai-log.csv`. These scenarios are planned validation.

Add focused fixtures for overlapping cancellation and an already pending renewal charge, a replaced vehicle and ended trip, and previous-service-date departures after midnight. Compare the renewal result with the producer's PAS-018 behavior. For SC-003 drive the server scenarios using the 012 script or documented fixtures on the candidate base.

## US1 commit checks

From the repository root, run these checks with the README test database available for producer integration tests:

```sh
(cd web && npm test -- src/pages/TicketPage.test.tsx)
cargo test -p core-api --locked --test pass_purchase --test pass_cancel --test pass_renewal_unknown
```

In the disposable Compose stack, run the SC-001 and SC-002 scenarios above. For checkout recovery, include reload before the original purchase resolves and verify the submitted fare remains the original one. For cancellation, include both a lost DELETE response and a successful DELETE followed by a failed wallet read. Verify recovery through the wallet, hidden controls for ineligible passes and isolation when changing accounts while a request is pending. Keep producer PAS-018 evidence and the browser wallet result identifiable in the log.
