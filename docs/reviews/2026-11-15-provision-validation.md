# Provisioning readiness fix — 2026-11-15

Requirement: NFR-07, with NFR-04/PROC-01 validation evidence. Follow-up to the Container checks failure on [PR #59, run 43113704915](https://github.com/Lufas360/MetroIsJustABus/actions/runs/43113704915).

Luís approved: “Apply and validate the fix”. No independent human code review is claimed.

## Change

`scripts/provision_e2e.py` now waits for a successful authenticated TCP `SELECT 1` against the isolated test database server. The previous socket-based `pg_isready` could succeed against PostgreSQL's temporary initialization server, which subsequently stops before the final server starts. The retry loop remains bounded to 120 attempts with a 250 ms delay. Provisioning failures now show captured stderr rather than only a subprocess exit status.

The TCP probe uses the disposable container's existing development fixture password. No application, database provisioning SQL, existing volumes or deployment configuration is changed.

`provision-readiness.patch` is the final applied diff; its initial version was a proposal. The first proposal omitted the password required by TCP authentication; that was corrected before the successful execution below.

## Actual checks

- `python3 scripts/provision_e2e.py`: passed against a disposable PostgreSQL 17 Alpine container. Provisioning twice preserved data; unexpected ownership was rejected and existing data remained intact.
- Controlled comparison: restored only the old socket readiness probe in an isolated temporary copy, retaining the improved provisioning diagnostics. The scenario failed with exit status 2 in the subsequent `CREATE TABLE retained` SQL invocation. This reproduces the original probe's startup instability locally; it is not proof of the exact hidden server error in the historical CI run, whose first provisioning call failed instead.
- `cargo fmt --all -- --check`: passed.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: passed.
- `cargo build --workspace --locked`: passed.
- `cargo test --workspace --locked`: passed with a disposable PostgreSQL database. One existing NATS retention test remained ignored because it requires its separate isolated NATS scenario; doc tests passed.
- `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --locked`: passed.
- `python3 -m unittest discover -s tests -v` with the disposable database: 86 tests passed. Existing Python 3.15 HTTPError ResourceWarnings appeared; they did not fail the suite.
- `docker compose config -q`: passed.
- Evidence CSV column counts and Python syntax parsing: passed.

Docker Desktop initially was stopped; it was started with approved access. Only containers created exclusively for this validation were removed; existing project containers were preserved.

## Limits

No fresh full Compose build/smoke/outage sequence, frontend/browser run, remote CI rerun, push, merge or deployment was performed for this fix. The changed test's real isolated container scenario passed locally. The tested workspace is Luís's existing implementation stack, not the newly merged purchase/payment code or teammates' unmerged review branches. The successful #62/#63/#65/#66/#69 CI runs recorded in the review report are separate remote evidence.

The existing-volume `payment_mock` integration follow-up remains separate; this test-readiness fix does not solve it.
