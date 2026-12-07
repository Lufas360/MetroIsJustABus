# Research and Clarifications: Staff network and schedule editing

The planning checkout recorded `50914df41b4d05354372de08b7843a4a749dded9` on 2026-12-05. The implementation compared against the later `develop` revision listed in the [handoff](handoff.md). [Backend contract reconciliation](contracts/backend.md).

- The merged 001 list/data views filter out retired records and restrict schedule browsing by service date and active kind. Merged 005 provided detail by ID, create, update and retire. The 010c producer adds the five collection GETs.
- Allow editing raw elapsed time and explicit unknown arrival. Surface prospective-network validation problems. Use dependency links and explicit, resumable retirement/replacement steps rather than cascading calls.

The user chose complete staff search in the first release and focused reuse of draft #59. The search uses five additive collection GETs, aligns with the existing staff access class and extends discovery without changing public or mutation behavior. The API shape, access rows and implementation await independent review. [Owner decision](handoff.md) · [Search API](contracts/staff-search-proposal.md) · [Producer plan](backend-dependency.md).

On 2026-12-05 the owner approved the slice's scope. That resolves the owner scope question and advances the manual clarification record. [Exact approval and pending gates](plan-review.md).

The drafts applied the local templates and analyze criteria manually. The implementation used that reviewed-for-scope plan and the owner’s subsequent instruction. Independent sign-off remains pending. [Review status](handoff.md).
