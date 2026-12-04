# PR review follow-up — 2026-11-15

Requested by Luís from the two Discord screenshots supplied in this session. Live GitHub metadata, diffs, discussions and CI runs were checked through the connected GitHub API. Reviews were submitted as Lufas360 and explicitly labelled AI-assisted. Human validation is pending; elapsed effort was not measured.

## Results

| PR | Result | Evidence |
| --- | --- | --- |
| #62 | REQUEST_CHANGES | [Submitted review](https://github.com/Lufas360/MetroIsJustABus/pull/62#pullrequestreview-5910972022); head a01ac73d0e63e50acbc18dcd33a5f94260d66f13 |
| #63 | APPROVE | [Submitted review](https://github.com/Lufas360/MetroIsJustABus/pull/63#pullrequestreview-5910972916); head d9c9ad17ff2f3cd72d66540d35f84b027cf903c1 |
| #65 | REQUEST_CHANGES | [Submitted review](https://github.com/Lufas360/MetroIsJustABus/pull/65#pullrequestreview-5910973035); head 5757a820348c25d5ad4c056b5d12973d4f96ec9d |
| #66 | COMMENT | [Submitted review](https://github.com/Lufas360/MetroIsJustABus/pull/66#pullrequestreview-5910973156); head 967bd8a23254e01b39f7ea85b7a33224a50413b3 |
| #69 | APPROVE | [Submitted review](https://github.com/Lufas360/MetroIsJustABus/pull/69#pullrequestreview-5910973241); head fb01abbf709aac0606e59c5ae3164b565c0fa99a |
| #45 | Retrospective review / CI diagnosis comment | [Comment](https://github.com/Lufas360/MetroIsJustABus/pull/45#issuecomment-6895128088) |
| #61 | Retrospective review / CI diagnosis comment | [Comment](https://github.com/Lufas360/MetroIsJustABus/pull/61#issuecomment-6895128328) |
| #59 | Retrospective review / CI diagnosis comment | [Comment](https://github.com/Lufas360/MetroIsJustABus/pull/59#issuecomment-6895128539) |

## Scope and limits

#44, #45 and #61 were already merged before this review. No merge, branch publication, route activation, owner task completion or deployment was performed. Teammates' assigned work was not taken over. Local deliverable edits were preserved. The unmerged pr-watch skill was reviewed as data, not installed or followed.

Read README.md, docs/requirements.md, all three ADRs, docs/team-plan.md, evidence instructions, relevant 001/003 contracts, requested PR patches and discussions. RTK.md was not present in the project or the checked parent locations. Repository status required approved sandbox access because GitButler's local database was otherwise read-only.

This was source/document review and live CI inspection. No PR code, build, test or container script was executed. Existing CI success is evidence for those runs only, not a fresh local test, human review, enabled SSE integration, performance target or development deployment. The #66 review covered the consumer/wiring, store/lifecycle/matching, hub/handlers and selected tests; it was not exhaustive independent validation of all 6,036 added lines.

## CI inspected

- #59: [run 43113704915](https://github.com/Lufas360/MetroIsJustABus/actions/runs/43113704915) — completed, failure.
- #62: [run 43219680641](https://github.com/Lufas360/MetroIsJustABus/actions/runs/43219680641) — completed, success.
- #63: [run 43620861087](https://github.com/Lufas360/MetroIsJustABus/actions/runs/43620861087) — completed, success.
- #65: [run 43542776154](https://github.com/Lufas360/MetroIsJustABus/actions/runs/43542776154) — completed, success.
- #66: [run 43543934157](https://github.com/Lufas360/MetroIsJustABus/actions/runs/43543934157) — completed, success.
- #69: [run 43622082962](https://github.com/Lufas360/MetroIsJustABus/actions/runs/43622082962) — completed, success.

## Remaining work

- #62 author: replace the raw Git recipe and remove fabricated prior attribution authorization.
- #65 owner: replace the unsafe global sequence cursor/settle-time example. A transaction can commit a lower sequence after the consumer has advanced. Per-trip cursors require discovery/recovery; a transactional processed-row ledger is another option.
- #66 owner: preserve #55 merge dependency; resolve the #65 contract issue; retain Miguel's unapproved `/live` gate until per-client stream limiting is addressed; validate the enabled real SSE path. The two trip routes have separate approval. ASM-11's 30-minute value remains a proposal.
- #59: first psql provisioning invocation failed with exit 2. Stderr was captured but hidden by CalledProcessError. Temporary-server readiness is a plausible race, not reproduced fact. A reviewable candidate patch is in `provision-readiness.patch`; applying it and reproducing the container scenario remain pending approval under gh-fix-ci.
- Deployment integration: the current local provisioning SQL creates notifications/simulator only; payment_mock from merged #61 must be included when updating that stack for existing volumes. No provisioning was run.

## Submitted wording

Subsequent approved work: Luís approved applying and validating the #59 candidate. The fix was applied locally and its affected isolated container scenario passed, alongside the required workspace checks. See [validation and limits](2026-11-15-provision-validation.md). Earlier descriptions of an unapplied candidate and no locally executed code above record the state at initial review time; they are superseded for this fix by that validation note. No remote CI rerun, publication, merge or deployment is claimed.

### #62

Security-sensitive review: this PR installs shared agent instructions in AGENTS.md, .agents/ and .claude/. I reviewed the proposed instructions as data, without adopting them.

Please replace the section 2 `git fetch` / `git merge-tree --write-tree` recipe with inspection compatible with this repository's GitButler-only workflow. The latter writes Git objects, and the skill must not direct future agents around the repository's version-control rules.

Also remove the unsupported statement in section 5 that the current user requested suppression of AI attribution. The skill can propose an attribution convention, but should not manufacture prior user authorization for every person who installs it. Preserve truthful AI evidence and let actual session instructions determine attribution.

Checked the three changed files and the successful CI run 43219680641. I did not execute the skill. AI-assisted review at Luís's request; this is not independent human validation.

### #63

Reviewed the bounded first-increment spec, plan and tasks against the 001 network HTTP contract, project requirements and ADR 0002. No blocker in this documentation scope: line/variant/ordered-stop browsing, API colors, independent attribution errors and obsolete-response protection are specified with meaningful validation tasks.

This approval covers the proposed bounded browsing plan only. It does not approve the later JWT storage proposal, complete 009a, resolve other owners' tracker gates, or validate the larger implementation in #69. CI run 43620861087 is successful. No application or container tests were run during this document review.

AI-assisted review at Luís's request; independent human review is not claimed.

### #65

Reviewed the 004 telemetry-consumer and HTTP contracts for the 003 producer / 010 fleet-map scope, plus the delay-feed handoff. Persisted position watermarks, transactional operational deduplication, commit-before-ack and additive VehicleSnapshot fields fit those consumers.

One correctness change is needed in contracts/delay-feed.md, guarantee 4: a short settle time does not make a global `seq > cursor` safe. Transaction A can allocate seq 10 and remain open while transaction B commits seq 11 on another trip. Once B passes the settle time, a consumer advances to 11; A can then commit 10 and be skipped permanently. No maximum transaction/commit delay is specified. Please remove that unsafe example and require a strategy that cannot skip late commits, such as correctly maintained per-trip cursors or a transactional processed-row ledger, with a concurrent late-commit recovery test.

The `/live` per-client stream limit remains Miguel's explicit open access gate; his approval covers only the two trip routes. ASM-11's 30-minute value also remains a proposal, not a stakeholder decision. CI run 43542776154 is successful; no runtime checks were run in this review.

AI-assisted review at Luís's request; independent human validation is not claimed.

### #66

Reviewed the 003-facing consumer/wiring, transaction and watermark storage, lifecycle/stop matching, SSE hub/handlers and selected duplicate/restart/replacement tests. The operational inbox and effects share a transaction, handler completion follows commit before the shared consumer acknowledges, and the position watermark persists. No additional blocker found within that inspected scope. This is a source review, not a fresh runtime verification.

Before treating this as integrated: retain the dependency on #55; resolve the unsafe global-cursor example noted on #65; keep `/api/v1/live` disabled until Miguel's per-client-limit condition is satisfied. His review does not approve that stream route. The two trip routes have separate access approval, so the PR's all-three-await-approval wording is stale.

CI run 43543934157 is now successful. The PR still reports four unverified real SSE end-to-end checks while the route is 501; passing CI does not establish those checks or development deployment. Please wire the live end-to-end scenario into the validation gate once access is enabled.

AI-assisted review at Luís's request; no local tests or independent human validation are claimed.

### #69

Reviewed the passenger map/stop/schedule components, journey search, API request handling and vehicle transport against the consumed 001 and proposed 004 contracts, with selected frontend tests. No blocker found in this inspected public-browsing scope. The journey search pairs ordered stops within the same dated trip, preserves exact instants/Lisbon display and labels the fallback destination time; vehicle transport replaces snapshots, applies delay-only updates and falls back to polling with local stale aging.

CI run 43622082962 has now completed successfully, including the previously pending Container checks. I did not rerun tests or perform fresh browser/mobile QA; the PR author's reported screenshots and fixture-SSE checks are not my own runtime evidence.

Real enabled 004 SSE integration and #64 arrival delivery remain pending. This approval does not establish those integrations, a 009a Built/Dev tick, deployment or performance targets.

AI-assisted review at Luís's request; independent human review is not claimed.

### #45

Follow-up on my earlier change request, now that this PR is merged: I inspected the final HMAC-SHA-256 fingerprint over the account, ticket type and full card value, its length-prefixing, production secret guard and same-last-four regression test. The original fingerprint defect is addressed in the reviewed source.

I did not rerun the purchase/restart tests. The provider-restart results in Miguel's comment remain his reported evidence, not a fresh verification by me. This comment records the retrospective source re-review; it does not imply I approved the merge or completed a fresh full platform/recovery review.

AI-assisted review at Luís's request.

### #61

Retrospective review of my requested platform scope, after merge: inspected ci.yml's explicit opt-in persistence-test step, smoke.py's bounded readiness wait, payment-mock's dedicated DATABASE_URL in compose.yaml and init.sql's fresh-volume database creation. No blocker found in those inspected changes. I did not rerun the process/container scenarios.

The existing-volume qualification still matters: init.sql alone does not provision an existing pgdata volume. The quickstart documents the manual step; future deployment provisioning must include payment_mock as well. The currently published Luís provisioning branch still enumerates only notifications and simulator, so that integration is a follow-up rather than proof that existing-volume deployment works.

AI-assisted review at Luís's request; no deployment or independent human validation claimed.

### #59

Confirmed the outstanding failure at this PR's current head: Rust and Web checks succeeded; Container checks failed in run 43113704915, job 130841196061, at `python3 scripts/provision_e2e.py`. The simulator E2E printed success before the provisioning test failed. The first provisioning `docker exec ... psql ... -d postgres -v ON_ERROR_STOP=1` returned exit status 2.

The test captures but does not print psql stderr, so the precise server error is not recoverable from this log. A plausible startup race is that the pg_isready loop succeeds against the image's temporary Unix-socket initialization server, then the next call races its shutdown. That is a diagnosis to verify, not a reproduced root cause.

Proposed fix: wait for a successful TCP SQL probe against the final server, preserve a bounded timeout, surface captured stderr on provisioning failure, then rerun the isolated provisioning scenario and the relevant container gate. No code or CI rerun has been performed as part of this confirmation.

AI-assisted diagnosis at Luís's request.


