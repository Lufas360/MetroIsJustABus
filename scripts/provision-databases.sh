#!/usr/bin/env bash
# Idempotent existing-volume bootstrap (NFR-07); never delete/recreate pgdata.
set -euo pipefail
script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
docker compose exec -T postgres psql -U metro -d postgres -v ON_ERROR_STOP=1 < "$script_dir/../deploy/postgres/provision.sql"
