# Development evidence

Append one row per meaningful AI/agent-assisted task to `ai-log.csv`. Include human
review and fixes, not just generated output. Use ISO dates and minutes of active
work/review; write `not measured` instead of inventing timings or model names.

Link tasks, requirement IDs, branches/PRs, test results, and Actions run URLs.
Record rejected assumptions, defects, rework, agent autonomy, and human intervention.
Never log credentials or sensitive passenger data. Add workflow duration/failure
rate and deployed source SHA once actual pipeline runs exist.

Current setup evidence: initial directory contained only the brief; GitButler
initialization was denied by the filesystem sandbox; CLI network prevented GitHub
access; Docker daemon, rustfmt, and Clippy were unavailable. A native browser attempt
also failed to provide usable GitHub access. The process integration test attempt
was blocked by the sandbox denying socket binding. The user subsequently created
the private GitHub repository and initialized the local repository successfully
from their terminal. On 2026-10-06, approved access outside the sandbox allowed
GitHub publication: an empty `main` baseline and three dependent draft PRs.
The target/push remote is now `origin/main`/`origin`. Earlier environment limits
remain historical evidence; publication does not establish successful CI,
container runtime checks, or deployment.
