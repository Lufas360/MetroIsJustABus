#!/usr/bin/env bash
# GitHub Actions self-hosted runner job-started hook (ACTIONS_RUNNER_HOOK_JOB_STARTED).
# Enforces main-only push execution on the runner host independently of .github/workflows/ci.yml.
# Refuses any job unless repository, event name, and ref all match exactly.
set -euo pipefail

ALLOWED_REPOSITORY="Lufas360/MetroIsJustABus"
ALLOWED_EVENT_NAME="push"
# Each host sets the branch it deploys in its systemd drop-in (ADR 0005): staging develop, production main.
ALLOWED_REF="${METRO_RUNNER_ALLOWED_REF:-refs/heads/main}"
case "$ALLOWED_REF" in refs/heads/main|refs/heads/develop) ;; *) echo "runner job-started hook: METRO_RUNNER_ALLOWED_REF must be refs/heads/main or refs/heads/develop" >&2; exit 1 ;; esac

repo="${GITHUB_REPOSITORY:-}"
event="${GITHUB_EVENT_NAME:-}"
ref="${GITHUB_REF:-}"

errors=()
if [[ "$repo" != "$ALLOWED_REPOSITORY" ]]; then
  errors+=("GITHUB_REPOSITORY='${repo:-<unset or empty>}' (expected '${ALLOWED_REPOSITORY}')")
fi
if [[ "$event" != "$ALLOWED_EVENT_NAME" ]]; then
  errors+=("GITHUB_EVENT_NAME='${event:-<unset or empty>}' (expected '${ALLOWED_EVENT_NAME}')")
fi
if [[ "$ref" != "$ALLOWED_REF" ]]; then
  errors+=("GITHUB_REF='${ref:-<unset or empty>}' (expected '${ALLOWED_REF}')")
fi

if (( ${#errors[@]} > 0 )); then
  printf 'runner job-started hook: refusing job on self-hosted runner:' >&2
  for err in "${errors[@]}"; do
    printf ' %s;' "$err" >&2
  done
  printf '\n' >&2
  exit 1
fi

exit 0
