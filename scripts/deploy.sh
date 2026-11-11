#!/usr/bin/env bash
# Deploy an already tested bundle locally or on a future dedicated runner (NFR-05/07).
set -euo pipefail
: "${IMAGE_TAG:?Set IMAGE_TAG to the tested commit SHA}"
: "${DEPLOY_STATE_DIR:?Set a persistent directory outside the extracted bundle}"
[[ "$IMAGE_TAG" =~ ^[0-9a-f]{40}$ ]] || { echo "Expected a full commit SHA" >&2; exit 1; }
export COMPOSE_PROJECT_NAME="${DEPLOY_PROJECT_NAME:-metro-development}"
[[ "$COMPOSE_PROJECT_NAME" =~ ^[a-z0-9][a-z0-9_-]*$ ]] || { echo "Invalid project name" >&2; exit 1; }
mkdir -p "$DEPLOY_STATE_DIR"
DEPLOY_STATE_DIR=$(cd -- "$DEPLOY_STATE_DIR" && pwd)
previous=""
if [[ -f "$DEPLOY_STATE_DIR/current-sha" ]]; then
  previous=$(cat "$DEPLOY_STATE_DIR/current-sha")
  [[ "$previous" =~ ^[0-9a-f]{40}$ ]] || { echo "Invalid previous SHA" >&2; exit 1; }
fi
[[ -f source-sha && "$(cat source-sha)" == "$IMAGE_TAG" ]] || { echo "Bundle source SHA does not match IMAGE_TAG" >&2; exit 1; }
sha256sum --check images.tar.sha256
if [[ -f bundle.sha256 ]]; then sha256sum --check bundle.sha256; fi
docker load --input images.tar
release="$DEPLOY_STATE_DIR/releases/$IMAGE_TAG"
mkdir -p "$release"
cp compose.yaml "$release/compose.yaml"
# Retain relative bind mounts with their Compose file; rollback must not use new SQL.
mkdir -p "$release/deploy"
cp -R deploy/. "$release/deploy/"
mkdir -p "$release/scripts"
cp -R scripts/. "$release/scripts/"
cp compose.yaml "$DEPLOY_STATE_DIR/compose-$IMAGE_TAG.yaml"
export IMAGE_TAG
if docker compose -f "$release/compose.yaml" up -d --no-build --wait --wait-timeout 120 postgres \
    && docker compose -f "$release/compose.yaml" exec -T postgres psql -U metro -d postgres -v ON_ERROR_STOP=1 < "$release/deploy/postgres/provision.sql" \
    && docker compose -f "$release/compose.yaml" up -d --no-build --wait --wait-timeout 120 \
    && python3 "$release/scripts/smoke.py"; then
  printf '%s\n' "$IMAGE_TAG" > "$DEPLOY_STATE_DIR/current-sha.tmp"
  mv "$DEPLOY_STATE_DIR/current-sha.tmp" "$DEPLOY_STATE_DIR/current-sha"
  echo "Deployed $IMAGE_TAG"
else
  docker compose -f "$release/compose.yaml" logs --no-color
  if [[ -n "$previous" ]]; then
    export IMAGE_TAG="$previous"
    rollback="$DEPLOY_STATE_DIR/releases/$previous/compose.yaml"
    # Compatibility with bundles archived before full release-directory preservation.
    [[ -f "$rollback" ]] || rollback="$DEPLOY_STATE_DIR/compose-$previous.yaml"
    docker compose -f "$rollback" up -d --no-build --wait --wait-timeout 120
    previous_smoke="$DEPLOY_STATE_DIR/releases/$previous/scripts/smoke.py"
    [[ -f "$previous_smoke" ]] || previous_smoke=scripts/smoke.py
    python3 "$previous_smoke"
    echo "Rolled back to $previous" >&2
  else
    docker compose -f "$release/compose.yaml" down
    echo "Initial deployment failed; no previous version exists" >&2
  fi
  exit 1
fi
