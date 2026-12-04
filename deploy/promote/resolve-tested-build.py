#!/usr/bin/env python3
"""Find the staging-validated build that a push to `main` may promote (ADR 0005, T03 build once).

Releases reach `main` through a pull request from `develop`, so `main` gets a merge commit whose
second parent is the `develop` commit that staging deployed and tested. Production must deploy that
commit's bundle, never a rebuild. This script:

1. takes the pushed `main` commit and picks the `develop` commit it releases (the second parent of a
   merge, or the commit itself after a fast-forward);
2. refuses unless both commits have the same tree, so `main` contains nothing staging did not test;
3. finds the successful `develop` push run of the CI workflow for that commit, requires its
   *Deploy development* job (staging deploy and system tests) to have succeeded and its
   `deployment-<sha>` artifact to still exist.

It prints `sha=` and `run_id=` lines for $GITHUB_OUTPUT. Standard library only, so it runs on the
self-hosted runner. Needs GITHUB_TOKEN (actions:read, contents:read), GITHUB_REPOSITORY, GITHUB_SHA.
"""
import json
import os
import sys
import urllib.request

WORKFLOW_PATH = ".github/workflows/ci.yml"
STAGING_JOB = "Deploy development"
DEVELOP = "develop"


class Refused(Exception):
    """The pushed commit has no staging-validated build to promote."""


def released_commit(commit):
    """The develop commit a main commit releases: second parent of a merge, else itself."""
    parents = [p["sha"] for p in commit["parents"]]
    return parents[1] if len(parents) == 2 else commit["sha"]


def choose(main_commit, released, runs, jobs_of, artifacts_of):
    """Return (sha, run_id) to promote, or raise Refused with the reason."""
    if main_commit["commit"]["tree"]["sha"] != released["commit"]["tree"]["sha"]:
        raise Refused(
            f"main {main_commit['sha'][:7]} differs from develop {released['sha'][:7]}: "
            "release only what staging tested (merge develop into main, nothing else)"
        )
    sha = released["sha"]
    candidates = [
        r for r in runs
        if r.get("head_sha") == sha and r.get("head_branch") == DEVELOP and r.get("event") == "push"
        and r.get("path", "").split("@")[0] == WORKFLOW_PATH and r.get("conclusion") == "success"
    ]
    if not candidates:
        raise Refused(f"no successful develop CI run for {sha[:7]}; push it to develop first")
    for run in sorted(candidates, key=lambda r: r["run_number"], reverse=True):
        staged = [j for j in jobs_of(run["id"]) if j["name"] == STAGING_JOB]
        if not staged or staged[0]["conclusion"] != "success":
            continue
        names = {a["name"] for a in artifacts_of(run["id"]) if not a.get("expired")}
        if f"deployment-{sha}" in names:
            return sha, run["id"]
    raise Refused(
        f"develop {sha[:7]} has no run whose staging deploy succeeded with an unexpired "
        f"deployment-{sha} artifact (artifacts are kept 7 days)"
    )


def _api(path):
    request = urllib.request.Request(
        f"https://api.github.com/repos/{os.environ['GITHUB_REPOSITORY']}{path}",
        headers={
            "Authorization": f"Bearer {os.environ['GITHUB_TOKEN']}",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
        },
    )
    with urllib.request.urlopen(request, timeout=30) as response:
        return json.load(response)


def main():
    main_commit = _api(f"/commits/{os.environ['GITHUB_SHA']}")
    released = _api(f"/commits/{released_commit(main_commit)}")
    runs = _api(f"/actions/runs?head_sha={released['sha']}&branch={DEVELOP}&event=push&per_page=50")
    try:
        sha, run_id = choose(
            main_commit,
            released,
            runs["workflow_runs"],
            lambda run_id: _api(f"/actions/runs/{run_id}/jobs?per_page=100")["jobs"],
            lambda run_id: _api(f"/actions/runs/{run_id}/artifacts?per_page=100")["artifacts"],
        )
    except Refused as reason:
        print(f"Refusing to promote: {reason}", file=sys.stderr)
        return 1
    print(f"sha={sha}")
    print(f"run_id={run_id}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
