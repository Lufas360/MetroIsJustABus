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

State directory contents (written by `scripts/deploy.sh`): `current-sha` (deployed commit),
`compose-<sha>.yaml` (Compose file of each deployed commit, used for rollback) and
`bundles/<sha>/` (the first deploy, done by hand).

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

All published ports bind to `127.0.0.1` (core 8080, notifications 8081, web 8082, gateway
8083, simulator 8084, payment-mock 8085, Postgres 5432, NATS 4222). Use the SSH tunnel to
reach them. Compose project name: `metro-development`. Containers use
`restart: unless-stopped` and Docker is enabled at boot, so the stack comes back after a
reboot.

## CI/CD

`.github/workflows/ci.yml` (repository public since 2026-12-04, so hosted Actions are free):

1. Every PR, push to `main` and manual run: security checks (gitleaks, `cargo audit`,
   `npm audit`), Rust checks and web checks on GitHub-hosted runners, then container checks
   (build, smoke, end-to-end, outage/recovery).
2. Push to `main` only: the tested images, Compose file and scripts are uploaded once as the
   `deployment-<sha>` artifact (build once, deploy the same bundle everywhere).
3. *Deploy development* (continuous deployment to staging): runs automatically on the
   `metro-dev` runner, loads `$DEPLOY_STATE_DIR/metro.env`, and `scripts/deploy.sh` starts the
   stack, runs `scripts/smoke.py` and on failure restores the previous commit. The same job
   then runs the **integration and system tests against the deployed staging stack**
   (`network_e2e.py`, `auth_e2e.py`) on our own infrastructure. Destructive suites (outages,
   purchase recovery, the audit suite that creates many devices) run only in Container checks.
   `auth_e2e.py` leaves one revoked `e2e-bus-<time>` device per run on staging.
4. *Deploy production* (continuous delivery): waits for staging and its system tests to
   succeed, then for an
   approval of the `production` environment, then promotes the **same** artifact on the
   `metro-prod` runner with the production `metro.env`.

Traceability: commit SHA → `deployment-<sha>` artifact → images tagged `<sha>` →
`current-sha` in each state directory.

Repository variables: `ENABLE_DEV_DEPLOY=true`, `DEPLOY_STATE_DIR=/srv/metroisjustabus/staging`,
`ENABLE_PROD_DEPLOY=true`, `PROD_DEPLOY_STATE_DIR=/srv/metroisjustabus/production`.

Repository settings: `main` requires a PR, one approving code-owner review (never the
author), resolved conversations and passing Rust/Web/Container checks, with no force-push.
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
`GITHUB_EVENT_NAME` is `push`, and `GITHUB_REF` is `refs/heads/main`. Both the script and the
systemd drop-in are owned by `root`, so `metro-runner` cannot tamper with either:

```sh
# Run on each VM with <runner> = metro-staging (staging) or metro-prod (production):
sudo install -o root -g root -m 0755 deploy/runner/job-started.sh \
  /usr/local/libexec/metro-runner-job-started.sh
sudo install -d -o root -g root -m 0755 \
  /etc/systemd/system/actions.runner.Lufas360-MetroIsJustABus.<runner>.service.d
sudo tee /etc/systemd/system/actions.runner.Lufas360-MetroIsJustABus.<runner>.service.d/hook.conf >/dev/null <<'EOF'
[Service]
Environment=ACTIONS_RUNNER_HOOK_JOB_STARTED=/usr/local/libexec/metro-runner-job-started.sh
EOF
sudo chown root:root /etc/systemd/system/actions.runner.Lufas360-MetroIsJustABus.<runner>.service.d/hook.conf
sudo chmod 0644 /etc/systemd/system/actions.runner.Lufas360-MetroIsJustABus.<runner>.service.d/hook.conf
sudo systemctl daemon-reload
sudo systemctl restart actions.runner.Lufas360-MetroIsJustABus.<runner>.service
```

## Operating

```sh
ssh metro-staging 'docker ps --format "{{.Names}} {{.Status}}"'      # health
ssh metro-staging 'cat /srv/metroisjustabus/staging/current-sha'       # deployed commit
ssh metro-staging 'docker compose -p metro-development logs --tail 100 core-api'
ssh metro-staging 'systemctl status actions.runner.Lufas360-MetroIsJustABus.metro-staging'
```

**Manual deploy** (when Actions is unavailable): build the images for x86-64 (from an
Apple Silicon Mac, set `DOCKER_DEFAULT_PLATFORM=linux/amd64`) with `IMAGE_TAG=<full sha>`,
assemble the bundle exactly as the *Package* step in `ci.yml`, copy it to the VM, then as
`metro-runner` (or the operator user):

```sh
set -a; . /srv/metroisjustabus/staging/metro.env; set +a
IMAGE_TAG=<full sha> DEPLOY_STATE_DIR=/srv/metroisjustabus/staging bash scripts/deploy.sh
```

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

- **Deployment strategy.** `scripts/deploy.sh` recreates the stack (big bang) with automated
  rollback; a blue-green switch behind the web proxy is the planned replacement.
- **Internet access / domain.** Needs DEI approval; a Cloudflare Tunnel from the VM to the
  passenger web container is the proposed route.
- **Database backups**, TLS, monitoring and automatic image pruning.
- **Dedicated per-member SSH accounts** with key-only access.
