# Quickstart: Failure and Load Tests

Run only against a fresh, isolated local Compose project or an authorized
development environment. Never run failure injection against production or reuse a
shared project/volume. The full run is a release/development-deployment gate, not a
per-PR CI step.

## Prerequisites

- Docker with Compose v2 and Python 3.
- The tested service images/build and a reachable local Docker daemon.
- A unique `COMPOSE_PROJECT_NAME`, explicit tested revision/image tag, and test-only
  configuration. Do not print or store secrets in the report.
- Synthetic passenger accounts, issued tickets, and registered bus/validator
  devices are provisioned by the runner in the isolated environment.

## Start an isolated stack

```sh
export COMPOSE_PROJECT_NAME="metro-015-$(date -u +%Y%m%d%H%M%S)"
export IMAGE_TAG="<tested-image-tag>"
docker compose up --build -d --wait
```

Never use `docker compose down -v` on a shared project. Stop only the explicitly
named 015 project after collecting its results.

## Run outage and restart checks

```sh
python3 scripts/failure_load_e2e.py \
  --revision "$IMAGE_TAG" \
  --environment local-compose \
  --report "artifacts/015-failure-${COMPOSE_PROJECT_NAME}.json"
```

The runner checks schedule reads and issued-ticket validation during each NFR-10
supporting-component outage, then runs the per-container restart/event-recovery
matrix. Recovery requires functional checks within 60 seconds and matching durable
event/effect counts, not only a healthy process.

## Run NFR-12 load

```sh
python3 scripts/load_e2e.py \
  --revision "$IMAGE_TAG" \
  --environment local-compose \
  --passengers 100 \
  --read-percent 50 \
  --validation-percent 25 \
  --purchase-percent 25 \
  --buses 35 \
  --bus-interval-seconds 5 \
  --warmup-seconds 60 \
  --measure-seconds 300 \
  --minimum-successful-samples 1000 \
  --maximum-error-percent 1 \
  --report "artifacts/015-load-${COMPOSE_PROJECT_NAME}.json"
```

The report must include all attempts and errors, per-operation percentiles, sample
counts, and maximum bus-position age. A run with fewer than 1,000 successful
samples for any operation is unverified, not passed.

## Cleanup and evidence

```sh
docker compose down
```

Retain the JSON reports with the run evidence. Record the actual commands, results,
environment, failures, corrections, and human review in `docs/evidence/ai-log.csv`.
Do not claim a development-deployment or CI result unless that exact run occurred.
