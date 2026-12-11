# DEI VM setup (staging and production)

How the two DEI virtual machines are set up, how code reaches them, and how to operate
them. Set up on 2026-12-04; the agent log row for that date has the validation evidence.
Passwords and secrets are deliberately not in this file.

## Machines

| Role | Address | SSH alias | State |
| --- | --- | --- | --- |
| Staging | DEI private network | `metro-staging` | Development environment; its GitHub runner deploys every push to `main` (see *CI/CD*) |
| Production | DEI private network | `metro-prod` | Production environment (see *CI/CD* for how releases reach it) |

Both: Ubuntu 22.04.5 x86-64, 2 vCPU, 3.8 GiB RAM, 12 GB disk (about 2.6 GB free on each
after the first deploy). The machines sit on DEI's private network: they can reach the
internet, but nothing on the internet can reach them.

## Access

1. **DEI VPN.** On macOS, add *System Settings → VPN → L2TP over IPSec*: server
   `gw-vpn.dei.uc.pt`, account name = your DEI username **without** `@student.dei.uc.pt`,
   your DEI password, shared secret `dei` (published by DEI). If the log says
   `incorrect user shared secret`, open Keychain Access → System → the *IPSec Shared
   Secret* item → Access Control → allow all applications. `DEI.ovpn` uses `dev tap`,
   which current macOS does not support.
2. **SSH.** Ask a teammate to add your public key to the operator account's
   `~/.ssh/authorized_keys` on both VMs, then add to `~/.ssh/config` (host addresses, the SSH
   login user, and operator credentials are shared privately in the team channel, never in
   this public repository):

   ```sshconfig
   Host metro-staging
     HostName <staging address>
     User <vm-user>
     IdentityFile ~/.ssh/metro_vms
     IdentitiesOnly yes
   Host metro-prod
     HostName <production address>
     User <vm-user>
     IdentityFile ~/.ssh/metro_vms
     IdentitiesOnly yes
   ```
3. **`scripts/vm-connect.sh`** (macOS) connects the VPN, checks SSH to both VMs, and keeps a
   background tunnel serving the staging web app on <http://localhost:18082>.
   `scripts/vm-connect.sh web` also opens it; `staging`/`prod` open a shell. `orca.yaml` runs
   it when Orca creates a workspace. It uses `networksetup`, because `scutil --nc start`
   fails to read the L2TP shared secret.

## Layout on each VM

| Item | Staging | Production |
| --- | --- | --- |
| Docker Engine + Compose plugin | official Docker apt repo (29.10 / Compose 5.8) | same |
| `metro-runner` user | runs the GitHub runner; groups `docker` | same |
| Operator user | groups `docker`, `metro-runner` | same |
| State directory | `/srv/metroisjustabus/staging` (`metro-runner`, setgid group) | `/srv/metroisjustabus/production` (same layout) |
| Host env file | `/srv/metroisjustabus/staging/metro.env` (mode 640) | `/srv/metroisjustabus/production/metro.env` (mode 640) |
| GitHub runner | `/home/metro-runner/actions-runner`, systemd unit `actions.runner.Lufas360-MetroIsJustABus.metro-staging`, label `metro-dev` | same path, unit `...metro-prod`, label `metro-prod` |

State directory contents (written by `deploy/bluegreen/deploy.sh`): `active-color` (`blue` or
`green`), `current-sha` (commit serving traffic), `releases/<sha>/` (Compose files of each
release), `releases/<color>.sha` (commit in each color), `data/` (the data layer's Compose
files, copied once), `edge/default.conf` (generated router config) and `bundles/` (bundles
deployed by hand). Files from the earlier recreate deployments (`compose-<sha>.yaml`) are no
longer used.

**`metro.env`** holds the staging values for Compose: `BIND_HOST=127.0.0.1`,
`LOG_FORMAT=json`, random 32-byte values for `POSTGRES_PASSWORD`, `AUTH_SESSION_SECRET`,
`AUTH_SERVICE_TOKEN`, `AUDIT_FINGERPRINT_SECRET`, `PURCHASE_FINGERPRINT_SECRET` and
`QR_SIGNING_SECRET` (at least 32 bytes; required in production once feature 007 merges), and
`SEED_DEV_IDENTITIES=true`. Staging therefore runs core-api in **development mode with the
README demo accounts**. Never copy this file into git, GitHub secrets or chat. Changing
`POSTGRES_PASSWORD` after the first start does not change the password of the existing
database volume.

**Production `metro.env`** has its own random values for the same secrets plus
`APP_ENV=production`, `SEED_DEV_IDENTITIES=false`, `INITIAL_ADMIN_EMAIL` /
`INITIAL_ADMIN_PASSWORD` (the first administrator, created only while none exists) and
random `DEVICE_KEYS` for the simulated buses. In production core-api refuses to start with
development secrets or demo identities, so the README demo accounts do not exist there. Read
the admin password on the VM:
`sudo -u metro-runner grep INITIAL_ADMIN /srv/metroisjustabus/production/metro.env`.

### Blue-green layout ([ADR 0004](adr/0004-blue-green-deployment.md))

| Compose project | Containers | Swapped on release? |
| --- | --- | --- |
| `metro-data` | `postgres`, `nats`, `bus-simulator`, `edge` (nginx router) | no |
| `metro-blue` / `metro-green` | `core-api`, `notifications`, `telemetry-gateway`, `payment-mock`, `passenger-web` | yes: one active, the other stopped and kept for rollback |

Stable ports, all on `127.0.0.1` and served by the edge for the active color: core 8080,
notifications 8081, web 8082, gateway 8083, payment-mock 8085. The simulator publishes 8084,
Postgres 5432 and NATS 4222. Direct color ports, used for the pre-switch checks: blue
9080–9085, green 9180–9185. Each color has its own Docker network (`metro-blue`,
`metro-green`); the deploy script attaches `postgres`, `nats` and `edge` to both. The data
layer reuses the volumes `metro-development_pgdata` and `metro-development_natsdata` from
before blue-green, so Compose prints a harmless "volume already exists" warning. Use the SSH
tunnel to reach the ports. Containers use `restart: unless-stopped` and Docker is enabled at
boot, so the active color and the data layer come back after a reboot; a stopped color stays
stopped.

## CI/CD

`.github/workflows/ci.yml` (repository public since 2026-12-04, so hosted Actions are free):

Branch model ([ADR 0005](adr/0005-develop-and-main-branches.md)): feature PRs target `develop`;
a release is a PR from `develop` to `main`.

1. Every PR, push to `develop` or `main`, and manual run: security checks (gitleaks,
   `cargo audit`, `npm audit`), Rust checks and web checks on GitHub-hosted runners, then
   container checks (build, smoke, end-to-end, outage/recovery).
2. Push to `develop` only: the tested images, Compose file and scripts are uploaded once as the
   `deployment-<sha>` artifact (build once, deploy the same bundle everywhere).
3. *Deploy development* (continuous deployment to staging, on pushes to `develop`): runs automatically on the
   `metro-dev` runner, loads `$DEPLOY_STATE_DIR/metro.env`, and `deploy/bluegreen/deploy.sh`
   starts the release in the idle color, smoke-tests it on its own ports, switches the edge,
   smoke-tests through the stable ports and keeps the previous color for rollback; any failure
   leaves (or switches back to) the previous color. The same job
   then runs the **integration and system tests against the deployed staging stack**
   (`network_e2e.py`, `auth_e2e.py`) on our own infrastructure. Destructive suites (outages,
   purchase recovery, the audit suite that creates many devices) run only in Container checks.
   `auth_e2e.py` leaves one revoked `e2e-bus-<time>` device per run on staging.
4. *Deploy production* (continuous delivery, on pushes to `main`): after the checks pass and a
   team member approves the `production` environment, `deploy/promote/resolve-tested-build.py`
   takes the released `develop` commit (the second parent of the release merge), refuses unless
   `main` has exactly the same files as that commit, and finds that commit's `develop` run whose
   *Deploy development* job (staging deploy and system tests) succeeded. The job then promotes
   **that run's** `deployment-<sha>` artifact, never a rebuild, with the same blue-green script on
   the `metro-prod` runner and the production `metro.env`. A feature merged straight into `main`,
   a release older than 7 days (artifact expired) or a release whose staging deploy failed is
   refused; release again from `develop`.

Traceability: `main` release merge → its second parent (the tested `develop` SHA) →
`deployment-<sha>` artifact → images tagged `<sha>` → `current-sha` on staging and production.

Repository variables: `ENABLE_DEV_DEPLOY=true`, `DEPLOY_STATE_DIR=/srv/metroisjustabus/staging`,
`ENABLE_PROD_DEPLOY=true`, `PROD_DEPLOY_STATE_DIR=/srv/metroisjustabus/production`.

Repository settings: `main` and `develop` each require a PR, one approving code-owner review
(never the author), resolved conversations and passing Rust/Web/Container checks, with no
force-push. The `development` environment only accepts `develop`.
`.github/CODEOWNERS` gives pipeline and infrastructure paths to Luis and Miguel. The
`production` environment accepts approval from any collaborator except whoever triggered the
run, and only for `main`. Fork pull requests from outside contributors need approval before
running; secret scanning with push protection and Dependabot security updates are on.

**Self-hosted runner defence (`ACTIONS_RUNNER_HOOK_JOB_STARTED`).** Deploying over SSH from
GitHub-hosted runners is not possible here because both VMs sit inside DEI's private network
(`gw-vpn.dei.uc.pt`) and are unreachable from the public internet. Workflow-level guards alone
are not sufficient while the repository uses self-hosted runners: a same-repo pull request runs
its own copy of `.github/workflows/ci.yml`, so a collaborator's PR that edits the workflow could
drop `if: github.event_name == 'push'` and `environment: production` while still targeting
`[self-hosted, Linux, X64, metro-dev]` or `[self-hosted, Linux, X64, metro-prod]` before review.
To enforce main-only pushes independently of `ci.yml`, each VM installs
`deploy/runner/job-started.sh` via `ACTIONS_RUNNER_HOOK_JOB_STARTED`. The hook runs before any
workflow step and fails closed unless `GITHUB_REPOSITORY` is `Lufas360/MetroIsJustABus`,
`GITHUB_EVENT_NAME` is `push`, and `GITHUB_REF` is the host's branch: `METRO_RUNNER_ALLOWED_REF`
in the drop-in, `refs/heads/develop` on staging and `refs/heads/main` (the default) on
production; any other value is refused. Both the script and the
systemd drop-in are owned by `root`, so `metro-runner` cannot tamper with either:

```sh
# Run on each VM with <runner> = metro-staging (staging) or metro-prod (production):
sudo install -D -o root -g root -m 0755 deploy/runner/job-started.sh \
  /usr/local/libexec/metro-runner-job-started.sh
sudo install -d -o root -g root -m 0755 \
  /etc/systemd/system/actions.runner.Lufas360-MetroIsJustABus.<runner>.service.d
sudo tee /etc/systemd/system/actions.runner.Lufas360-MetroIsJustABus.<runner>.service.d/hook.conf >/dev/null <<'EOF'
[Service]
Environment=ACTIONS_RUNNER_HOOK_JOB_STARTED=/usr/local/libexec/metro-runner-job-started.sh
# Staging only; production keeps the default refs/heads/main:
Environment=METRO_RUNNER_ALLOWED_REF=refs/heads/develop
EOF
sudo chown root:root /etc/systemd/system/actions.runner.Lufas360-MetroIsJustABus.<runner>.service.d/hook.conf
sudo chmod 0644 /etc/systemd/system/actions.runner.Lufas360-MetroIsJustABus.<runner>.service.d/hook.conf
sudo systemctl daemon-reload
sudo systemctl restart actions.runner.Lufas360-MetroIsJustABus.<runner>.service
```

## Operating

```sh
ssh metro-staging 'docker ps --format "{{.Names}} {{.Status}}"'      # health
ssh metro-staging 'cat /srv/metroisjustabus/staging/{active-color,current-sha}'  # live color + commit
ssh metro-staging 'docker logs --tail 100 metro-$(cat /srv/metroisjustabus/staging/active-color)-core-api-1'
ssh metro-staging 'systemctl status actions.runner.Lufas360-MetroIsJustABus.metro-staging'
```

**Manual deploy** (when Actions is unavailable): build the images for x86-64 (from an
Apple Silicon Mac, set `DOCKER_DEFAULT_PLATFORM=linux/amd64`) with `IMAGE_TAG=<full sha>`,
assemble the bundle exactly as the *Package* step in `ci.yml`, copy it to the VM, then as
`metro-runner` (or the operator user):

```sh
set -a; . /srv/metroisjustabus/staging/metro.env; set +a
IMAGE_TAG=<full sha> DEPLOY_STATE_DIR=/srv/metroisjustabus/staging bash deploy/bluegreen/deploy.sh
```

**Roll back** to the previous color (seconds, no rebuild), as `metro-runner` with the env loaded:
`DEPLOY_STATE_DIR=/srv/metroisjustabus/<env> bash deploy/bluegreen/deploy.sh rollback` from any
release directory, e.g. `/srv/metroisjustabus/<env>/releases/<sha>`.

**Change the data layer** (PostgreSQL, NATS, edge or simulator settings) deliberately: update
`<state>/data/compose.yaml` and `<state>/data/deploy/`, then run
`docker compose -p metro-data --project-directory <state>/data -f <state>/data/compose.yaml
-f <state>/data/deploy/bluegreen/data.yaml up -d --no-deps postgres nats edge bus-simulator`
with the env and `EDGE_CONF_DIR=<state>/edge` set. Recreating `postgres` briefly stops the
database for both colors.

**Update the simulator.** A release never replaces it, so when its code or settings change, or
`scripts/smoke.py` expects something new from it, update it before that release or the pre-switch
check fails and the old color keeps serving (this happened on staging on 2026-12-07). With the env
loaded, `EDGE_CONF_DIR=<state>/edge` and `IMAGE_TAG` set to the new commit, whose images the failed
deploy already loaded:

1. create missing databases, which changes no existing one:
   `docker exec -i metro-data-postgres-1 psql -U metro -d postgres -v ON_ERROR_STOP=1 < deploy/postgres/provision.sql`;
2. copy `compose.yaml` and `deploy/` of that release to `<state>/data/`, keeping a copy of the old ones;
3. run the command above with only `bus-simulator` after `--no-deps`, so the database is not recreated;
4. run the failed deployment again.

**Database migrations** must stay compatible with the previous release: both colors share the
database during a release and after a rollback (expand now, remove in a later release).

**Simulated buses stuck "stale".** On `main` the simulator restarts its sequence at 1 when its
container restarts, and core-api ignores older sequences. If that happens, clear the three
simulated rows: `docker exec metro-data-postgres-1 psql -U metro -d core -c "delete from
vehicle_live where vehicle_id in ('bus-01','bus-02','bus-03')"` (done once on both hosts
after the blue-green cutover on 2026-12-04; open PR #55 persists the sequence).

**Re-register the runner** (new token from `gh api -X POST
repos/Lufas360/MetroIsJustABus/actions/runners/registration-token`): as `metro-runner` in
`~/actions-runner`, `./config.sh --unattended --replace --url
https://github.com/Lufas360/MetroIsJustABus --token <token> --name metro-staging --labels
metro-dev` (production: `--name metro-prod --labels metro-prod`), then
`sudo ./svc.sh install metro-runner && sudo ./svc.sh start`.

**Disk.** Each deploy loads about 750 MB of tagged images and nothing prunes them.
After confirming a deploy, delete images of commits older than the previous one
(`docker image ls`, `docker image rm <repo>:<old sha>`); keep the previous commit for
rollback.

## Not done yet

- **Real client address behind the edge.** The web proxy sees the edge as the client, so the
  sign-in limiter groups everyone; fix before any public entry point (ADR 0004).
- **Internet access / domain.** Needs DEI approval; a Cloudflare Tunnel from the VM to the
  passenger web container is the proposed route.
- **Database backups**, TLS, monitoring and automatic image pruning.
- **Dedicated per-member SSH accounts** with key-only access.
