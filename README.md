# MetroIsJustABus

Rust starter for the Automated Software Engineering 2026/2027 course project.
Based on `Automated_Software_Development_Project_Complete.v1.0.pdf` (2026-09-29).

This scaffold builds and tests three independently deployable processes: `core-api`,
`notifications`, and `passenger-web`. They currently expose only health endpoints;
the web process also serves a placeholder passenger page. Domain functionality,
component communication, persistence, authentication, and production infrastructure
remain to be implemented. The tiny standard-library HTTP server is for bootstrap
checks only; replace it with Axum/Tokio before implementing application APIs.

## Start locally

Install Rust via [rustup](https://rustup.rs/) and Docker with Compose v2.
The toolchain is pinned in `rust-toolchain.toml`; commit `Cargo.lock` changes.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
python3 -m unittest discover -s tests -v
docker compose up --build -d --wait
python3 scripts/smoke.py
```

Open <http://localhost:8082>. Core and notification probes are at
<http://localhost:8080/healthz> and <http://localhost:8081/healthz>.
Use `docker compose down` to stop the local stack. To run without Docker, use
`cargo run -p core-api`, `cargo run -p notifications`, and
`cargo run -p passenger-web` in separate terminals. Host processes bind to loopback
by default; container processes bind to their container interface.

## CI and delivery

`.github/workflows/ci.yml` adapts the Actions/Docker structure from the neighboring
`lufas360.github.io` project into actual checks:

1. All pull requests, pushes to `main`, and manual runs execute formatting, Clippy,
   unit/doc tests, process integration tests, and documentation checks.
2. Container checks build the three images, check health and the passenger page,
   stop notifications to check core availability, then check recovery.
3. The tested images, Compose file, deployment scripts, checksums, and source SHA
   become a `deployment-<sha>` Actions artifact.
4. A push to `main` deploys that exact bundle to the development self-hosted runner
   when `ENABLE_DEV_DEPLOY=true`. Deployment runs health checks and attempts to
   restore the previous images/configuration on failure.

CI works without deployment infrastructure. The deployment job is disabled until
the runner and variables are configured. Production deployment is a documented
next step, not an implemented workflow. GitHub Pages cannot host these backend
processes. See [infrastructure setup](docs/infrastructure.md).

## Start the project work

Read [the startup plan](docs/project-start.md), refine
[requirements and open questions](docs/requirements.md), and record significant
agent-assisted tasks in [the evidence log](docs/evidence/README.md).

Milestones from the brief: requirements **October 27**, working basic pipeline and
development deployment **November 17**, final operational system **December 11**.

## Repository and team collaboration

The private [Lufas360/MetroIsJustABus repository](https://github.com/Lufas360/MetroIsJustABus)
has been created, and the local repository has been initialized with GitButler.
Invite teammates through GitHub Settings -> Collaborators. Each contributor should
read this README, the project brief, and `AGENTS.md` before starting work.

Keep foundation, CI/delivery, and documentation changes in focused dependent
branches. Use `but diff` for changes and `but status` for stack topology. Update
with `but pull --check` followed by `but pull`. Publish an authorized stack from
its top branch using `but pr new <top-branch> --draft -t`; do not use `gh pr create`
for stacked PRs.

The GitButler target is `origin/main` and the push remote is `origin`. GitHub
`main` contains only empty initialization commits; the bootstrap is available for
review as a dependent draft stack: [Rust foundation](https://github.com/Lufas360/MetroIsJustABus/pull/1),
[CI and delivery](https://github.com/Lufas360/MetroIsJustABus/pull/2), and
[project documentation](https://github.com/Lufas360/MetroIsJustABus/pull/3).
GitHub publication succeeded with approved access outside the sandbox.

## Verification in this session

After correcting the initial CI formatting failure, local formatting, Clippy,
three Rust unit tests, doc tests, debug builds, documentation with warnings denied,
and all seven process/deployment tests passed with approved sandbox access.
Compose configuration validation passed. Earlier release builds and syntax checks
are recorded in the evidence log. Local Docker runtime checks remain unverified
because the daemon is unavailable. GitHub Actions [CI/delivery run](https://github.com/Lufas360/MetroIsJustABus/actions/runs/37443093107)
and [documentation stack run](https://github.com/Lufas360/MetroIsJustABus/actions/runs/37443097413)
passed Rust checks and container build, smoke, outage/recovery, and artifact checks.
Development deployment was skipped on these PR runs. See `docs/evidence/ai-log.csv`.
