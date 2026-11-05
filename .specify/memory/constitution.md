<!--
Sync Impact Report
Version change: 1.1.1 -> 1.2.0 (2026-11-05)
Modified principles:
  III. Contract-First Communication: no text change. The 1.1.1 rewording also added two
      rules (services MUST use `crates/platform`; unimplemented routes MUST return `501`
      naming their requirement). That is materially expanded guidance, so MINOR, not PATCH.
Earlier change 1.1.0 -> 1.1.1 (2026-11-04):
Modified principles:
  III. Contract-First Communication: removed the stale rule to replace the bootstrap
      standard-library HTTP server (the legacy `crates/service-health` crate was removed;
      all services already use Axum/Tokio via `crates/platform`). Wording only, PATCH.
Earlier change 1.0.0 -> 1.1.0 (2026-10-18):
Modified principles:
  IV. Failure-Aware Correctness: "trip capacity (FR-05)" was named as a concurrency
      invariant, implying an enforced limit. Replaced by decision D-14: occupancy is
      derived only from bus door sensors, is independent of ticketing, and capacity is
      advisory. Resolves inconsistency AMB-15 in the M1 requirements document.
Added sections: none
Removed sections: none
Previous change: (unratified template) -> 1.0.0 (2026-10-14), all five principles filled.
Follow-up TODOs:
  - Amendments 1.1.0, 1.1.1 and 1.2.0 need approval by the team members owning core-api and telemetry.
  - RATIFICATION_DATE set to the date of first adoption in this repository (2026-10-14);
    the team has not yet formally reviewed it. Confirm or correct after team review.
  - Open questions in docs/requirements.md remain unanswered stakeholder decisions and are
    deliberately not encoded here.
-->
# MetroIsJustABus Constitution

## Core Principles

### I. Independent Deployable Components
The core backend (`core-api`), the notification process (`notifications`) and the passenger
web application (`passenger-web`) MUST remain separately buildable, testable and deployable.
A component MUST NOT require another component's process, memory or database schema to
start; cross-component interaction happens only through documented interfaces.
Decomposition changes MUST be recorded in an ADR under `docs/adr/`.

Rationale: the project brief (NFR-01) requires independent core, supporting and web
components, and failure isolation depends on boundaries that are real rather than nominal.

### II. Requirements Traceability and Honest Status
Every behavior change MUST cite at least one requirement ID (FR, NFR or PROC) from
`docs/requirements.md` and MUST be accompanied by validation that exercises that
requirement. Proposed architecture and unanswered questions MUST NOT be treated as
confirmed stakeholder decisions; answers MUST be recorded with source, date, owner and
affected requirement IDs. Claims about CI results, deployed environments, domain
functionality or production readiness MUST be backed by actual run or probe evidence;
generated configuration or health probes alone are insufficient.

Rationale: the source of truth is `Automated_Software_Development_Project_Complete.v1.0.pdf`,
and unverifiable claims undermine the evidence the course assesses.

### III. Contract-First Communication
Synchronous APIs and asynchronous events (NFR-02) MUST have explicit, versioned contracts
agreed before implementation, with contract tests on both producer and consumer sides.
Breaking a contract MUST follow a documented versioning or migration path. Services MUST
use the shared Axum/Tokio platform crate (`crates/platform`); a route that is not yet
implemented MUST return `501` naming its requirement rather than a placeholder response.

Rationale: independently deployed components can only evolve safely against stable,
tested interfaces.

### IV. Failure-Aware Correctness (NON-NEGOTIABLE)
Behavior that crosses a process, network or persistence boundary MUST define and test its
handling of concurrency, duplicate requests or events (idempotency), timeouts, retries,
partial outages and recovery (NFR-03). Ticket validity (FR-04) MUST be tested under
concurrent access. Occupancy (FR-05, FR-11) MUST be derived only from bus door-sensor
counts and MUST tolerate duplicate and out-of-order telemetry; ticketing and occupancy
MUST NOT change each other, and capacity is advisory (FR-30). A notification outage MUST
NOT make core functionality unavailable, and recovery MUST be demonstrated by a test.

Rationale: distributed correctness defects are rarely found by happy-path tests, and the
brief explicitly grades failure handling.

### V. Verified AI-Assisted Development
AI assistance is expected throughout the lifecycle (PROC-01), but AI output MUST be
independently validated by actual checks and human review before acceptance. Meaningful
AI tasks, the checks run, failures, corrections and human interventions MUST be appended
to `docs/evidence/ai-log.csv`. Evidence, timings and model names MUST NOT be invented;
use `not measured` when unknown. Credentials and sensitive passenger data MUST NOT be
logged anywhere.

Rationale: the course requires demonstrable, honest evidence of AI use and human control.

## Delivery and Technology Constraints

- Services are Rust in a Cargo workspace, pinned by `rust-toolchain.toml`; `Cargo.lock`
  changes MUST be committed.
- Local and development environments MUST be reproducible through containers and Compose
  (NFR-07). Development and production environments MUST remain separate (NFR-06).
- Deployed artifacts MUST be built once, tested, and traceable from source SHA to artifact
  to deployed version (NFR-05). Deployment MUST run health checks and attempt rollback on
  failure.
- Secrets MUST NOT be committed; they MUST be supplied through environment or CI secret
  configuration.
- Production deployment is not implemented; no document may describe it as available until
  it is built and exercised.

## Development Workflow and Quality Gates

- Version control uses GitButler: `but status` for topology, `but diff` for changes,
  `but pull --check` then `but pull` to update. Raw Git writes and `gh pr create` MUST
  NOT be used. Authorized stacks are published with `but pr new <top-branch> --draft -t`.
- Work MUST be organized in focused branches, with dependent work stacked above its
  dependency and unrelated work preserved.
- Before code work is declared complete, the following MUST pass: `cargo fmt --all --
  --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, unit and
  doc tests, process integration tests, and relevant container checks from the README.
  Any check blocked by the environment MUST be reported as unverified, not as passed.
- Reviews MUST verify constitution compliance, requirement linkage and the evidence-log
  entry for the change.
- Milestones from the brief: requirements 2026-10-27, working pipeline and development
  deployment 2026-11-17, final operational system 2026-12-11.

## Governance

This constitution supersedes other project practices where they conflict. `AGENTS.md`,
`README.md` and `docs/` provide runtime guidance and MUST be kept consistent with it.

- **Amendments**: proposed through a reviewed pull request that states the change,
  rationale and any migration needed for existing work. Approval requires agreement of
  the team members who own the affected areas.
- **Versioning**: semantic. MAJOR for backward-incompatible removal or redefinition of a
  principle; MINOR for a new principle or section or materially expanded guidance; PATCH
  for clarifications and wording.
- **Compliance review**: each pull request review MUST check compliance with this
  constitution; deviations MUST be justified in the PR description and, if lasting,
  recorded in an ADR.

**Version**: 1.2.0 | **Ratified**: 2026-10-14 | **Last Amended**: 2026-11-05
