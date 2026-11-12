# MetroIsJustABus agent context

Read `README.md`, `docs/requirements.md`, and the applicable ADRs before changing
behavior. The source project brief is
`Automated_Software_Development_Project_Complete.v1.0.pdf`. Proposed architecture
and unanswered requirements are not confirmed stakeholder decisions.

- Keep core backend, notifications, and passenger web independently deployable.
  Services run on Axum/Tokio through `crates/platform`; routes that return `501`
  are scaffolds naming the requirement that will implement them.
- Link behavior changes to requirement IDs and meaningful validation. Include
  concurrency, duplicates, timeout and recovery scenarios when the behavior needs them.
- Record AI tasks, actual checks, failures, corrections, and human review in
  `docs/evidence/ai-log.csv`; never invent evidence or elapsed effort.
- Use GitButler for version-control inspection and changes. Use `but diff` for
  changes and `but status` for topology. Keep focused branches and stack dependent
  work above its dependency. Preserve unrelated work.
- Update with `but pull --check`, then `but pull`. Publish authorized stacks with
  `but pr new <top-branch> --draft -t`. Do not use raw Git writes or `gh pr create`.
- Before completing code work, run formatting, Clippy, unit/doc tests, process
  integration tests and relevant container checks from the README. Report any
  checks blocked by the environment as unverified.
- Do not claim GitHub Actions, a deployed environment, domain functionality, or
  production readiness based only on generated configuration or health probes.
- To list the pull requests waiting for the signed-in GitHub user (`pr-watch list`) or analyse one and propose a reply for that user's approval (`pr-watch <number>`), follow
  `.agents/skills/pr-watch/SKILL.md`; it is shared by every agent and run only on request.
