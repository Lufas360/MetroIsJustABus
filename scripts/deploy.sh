#!/usr/bin/env bash
# Run from the extracted deployment bundle on the dedicated development runner.
set -euo pipefail
: "${IMAGE_TAG:?Set IMAGE_TAG to the tested commit SHA}"
: "${DEPLOY_STATE_DIR:?Set a persistent directory owned by the runner, outside its checkout}"
[[ "$IMAGE_TAG" =~ ^[0-9a-f]{40}$ ]] || { echo "Expected a full commit SHA" >&2; exit 1; }
mkdir -p "$DEPLOY_STATE_DIR"
previous=""
if [[ -f "$DEPLOY_STATE_DIR/current-sha" ]]; then
  previous=$(cat "$DEPLOY_STATE_DIR/current-sha")
  [[ "$previous" =~ ^[0-9a-f]{40}$ ]] || { echo "Invalid previous SHA" >&2; exit 1; }
fi
sha256sum --check images.tar.sha256
docker load --input images.tar
export IMAGE_TAG
# Archive each compose file so rollback uses the previous configuration too.
cp compose.yaml "$DEPLOY_STATE_DIR/compose-$IMAGE_TAG.yaml"
if docker compose -p metro-development up -d --no-build --wait --wait-timeout 120 \
    && python3 scripts/smoke.py; then
  printf '%s\n' "$IMAGE_TAG" > "$DEPLOY_STATE_DIR/current-sha.tmp"
  mv "$DEPLOY_STATE_DIR/current-sha.tmp" "$DEPLOY_STATE_DIR/current-sha"
  echo "Deployed $IMAGE_TAG"
else
  docker compose -p metro-development logs --no-color
  if [[ -n "$previous" ]]; then
    export IMAGE_TAG="$previous"
    docker compose -p metro-development -f "$DEPLOY_STATE_DIR/compose-$previous.yaml" \
      up -d --no-build --wait --wait-timeout 120
    echo "Rolled back to $previous" >&2
  else
    docker compose -p metro-development down
    echo "Initial deployment failed; no previous version exists" >&2
  fi
  exit 1
fi
