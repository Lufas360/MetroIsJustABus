# Quickstart: Failure and Load Tests

Run only against a fresh, isolated local Compose project using the local Docker
context and loopback-published APIs. The runners reject remote Docker contexts,
non-loopback endpoints, external/shared volumes, and non-unique project names.
Never run failure injection against production.

## Prerequisites

- Docker Desktop with Compose v2 and Python 3 installed on Windows.
- Run these commands from the repository root in PowerShell.
- A unique Compose project and explicit tested image tag; the report contains no
  credentials, tokens, card numbers, QR payloads, or passenger data.
- The Compose development identities, payment-mock, PostgreSQL and NATS services.
  The runners provision their own synthetic passenger and bus identities.

## Start an isolated stack

```powershell
$suffix = [guid]::NewGuid().ToString("N").Substring(0, 8)
$env:COMPOSE_PROJECT_NAME = "metro-015-$([DateTime]::UtcNow.ToString('yyyyMMddHHmmss'))-$suffix"
$env:IMAGE_TAG = "015-test"
docker compose up --build -d --wait
```

The project name creates separate PostgreSQL and NATS volumes. Do not set
`COMPOSE_FILE` to a shared stack, use a remote Docker context, or run `docker
compose down -v`.

## Run outage and restart checks

```powershell
py -3 scripts\failure_load_e2e.py `
  --revision $env:IMAGE_TAG `
  --environment local-compose `
  --report "artifacts\015-failure-$env:COMPOSE_PROJECT_NAME.json"
```

The runner stops only the named services in this project, verifies schedule reads
and an already-issued ticket during the NFR-10 outages, and restores each service
before proceeding. The restart matrix uses a 60-second functional-recovery limit.
Durable event checks trace a synthetic disruption from the core outbox through the
notifications processed marker and passenger inbox, including a duplicate-event
delivery. Exit status is `0` passed, `1` failed, or `2` unverified.

## Run NFR-12 load

```powershell
py -3 scripts\load_e2e.py `
  --revision $env:IMAGE_TAG `
  --environment local-compose `
  --report "artifacts\015-load-$env:COMPOSE_PROJECT_NAME.json"
```

The fixed workload is 100 closed-loop workers, one request in flight per worker,
no artificial think-time, deterministic 50/25/25 read/validation/purchase
assignment, and 35 synthetic buses reporting every five seconds. It warms up for
one minute, then measures for five minutes. Each operation requires 1,000
successful samples; the report includes attempted/successful/failed counts,
p50/p95/p99 latency, the 1% error limit, and maximum observed position age.
Insufficient samples are unverified, not passed.

## Cleanup and evidence

```powershell
docker compose down
```

This removes the project's containers and network but preserves its named data
volumes. Keep the JSON reports with the run evidence. Record actual commands,
results, failures, corrections, and human review in `docs/evidence/ai-log.csv`.
Do not claim a development-deployment or CI result unless that exact run occurred.
