#!/usr/bin/env bash
# Package existing, tested image tags; never rebuild while packaging (NFR-05).
set -euo pipefail
: "${IMAGE_TAG:?Set IMAGE_TAG to the full source SHA used to build and test these images}"
[[ "$IMAGE_TAG" =~ ^[0-9a-f]{40}$ ]] || { echo "Expected a full commit SHA" >&2; exit 1; }
out=${1:?Provide a new output directory}
[[ ! -e "$out" ]] || { echo "Output already exists; refusing to overwrite" >&2; exit 1; }
mkdir -p "$out/scripts"
# Each source/tag association is the caller's tested build; health is not feature proof.
docker compose config --images | sort -u > "$out/images.list"
images=()
while IFS= read -r image; do images+=("$image"); done < "$out/images.list"
[[ ${#images[@]} -gt 0 ]] || { echo "No images configured" >&2; exit 1; }
docker save --output "$out/images.tar" "${images[@]}"
cp compose.yaml "$out/compose.yaml"
cp -R deploy "$out/deploy"
cp scripts/deploy.sh scripts/smoke.py scripts/provision-databases.sh "$out/scripts/"
printf '%s\n' "$IMAGE_TAG" > "$out/source-sha"
(cd -- "$out" && sha256sum images.tar > images.tar.sha256)
python3 - "$out" <<'PY_MANIFEST'
import hashlib
from pathlib import Path
import sys
root = Path(sys.argv[1])
files = [root / 'compose.yaml', root / 'source-sha', *sorted((root / 'deploy').rglob('*')), *sorted((root / 'scripts').rglob('*'))]
with (root / 'bundle.sha256').open('w') as output:
    for path in files:
        if path.is_file():
            output.write(f'{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.relative_to(root)}\n')
PY_MANIFEST
echo "Packaged source $IMAGE_TAG in $out"
